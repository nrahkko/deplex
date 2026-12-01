//! OpenID Connect -asiakas (mikä tahansa discoveryä tukeva palvelin: Authentik, Keycloak, Pocket ID, Authelia, Zitadel…). Selain ei koskaan näe tokeneita:
//! koodi vaihdetaan palvelimella ja id_token validoidaan täällä.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use serde::Deserialize;
use tokio::sync::RwLock;
use url::Url;

const DISCOVERY_TTL: Duration = Duration::from_secs(3600);
const JWKS_TTL: Duration = Duration::from_secs(3600);
const JWKS_MIN_REFRESH: Duration = Duration::from_secs(60);
/// Hyväksytyt allekirjoitusalgoritmit (epäsymmetriset).
const ALLOWED_ALGS: &[Algorithm] = &[
    Algorithm::RS256,
    Algorithm::RS384,
    Algorithm::RS512,
    Algorithm::PS256,
    Algorithm::PS384,
    Algorithm::PS512,
    Algorithm::ES256,
    Algorithm::ES384,
    Algorithm::EdDSA,
];
const BACKCHANNEL_EVENT: &str = "http://schemas.openid.net/event/backchannel-logout";

#[derive(Clone, Debug, Deserialize)]
pub struct Discovery {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub end_session_endpoint: Option<String>,
    /// Asiakkaan tunnistustavat token-pyynnössä. Puuttuu = `client_secret_basic` (OIDC Discovery 1.0 oletus).
    #[serde(default)]
    pub token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    id_token: String,
}

#[derive(Debug, Deserialize)]
struct TokenError {
    error: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IdClaims {
    pub sub: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub given_name: Option<String>,
    #[serde(default)]
    pub preferred_username: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    /// Ryhmät `DEPLEX_OIDC_GROUPS_CLAIM`-väitteestä (täytetään validoinnissa, ks. [`groups_from`]).
    #[serde(skip)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub auth_time: Option<i64>,
    #[serde(default)]
    pub sid: Option<String>,
    /// Matrix-nimi Authentikin käyttäjäattribuutista `matrix` (scope `matrix`, beta.21).
    #[serde(default)]
    pub matrix_localpart: Option<String>,
}

impl IdClaims {
    pub fn display_name(&self) -> String {
        self.name
            .clone()
            .or_else(|| self.given_name.clone())
            .or_else(|| self.preferred_username.clone())
            .unwrap_or_else(|| "Käyttäjä".to_string())
    }
}

#[derive(Debug, Deserialize)]
pub struct LogoutClaims {
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub sid: Option<String>,
    #[serde(default)]
    events: serde_json::Value,
    #[serde(default)]
    nonce: Option<serde_json::Value>,
    iat: i64,
}

pub struct Oidc {
    http: reqwest::Client,
    issuer: String,
    client_id: String,
    client_secret: String,
    scopes: String,
    redirect_uri: String,
    /// Väite, josta ryhmät luetaan (`DEPLEX_OIDC_GROUPS_CLAIM`, oletus `groups`). Pisteet erottavat sisäkkäiset
    /// kentät, esim. Keycloakin `realm_access.roles`.
    groups_claim: String,
    /// Ryhmät, joilla pääsee sisään (`*` = kaikki), ja ylläpitäjien ryhmä.
    pub allowed_groups: Vec<String>,
    pub admin_group: String,
    /// Kirjautumispainikkeen nimi (esim. "Authentik"); tyhjä = yleinen teksti.
    pub label: String,
    discovery: RwLock<Option<(Discovery, Instant)>>,
    jwks: RwLock<Option<(JwkSet, Instant)>>,
}

pub struct AuthorizeParams<'a> {
    pub state: &'a str,
    pub nonce: &'a str,
    pub code_challenge: &'a str,
    pub reauth: bool,
}

impl Oidc {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        issuer: &str,
        client_id: &str,
        client_secret: &str,
        scopes: &str,
        redirect_uri: &str,
        groups_claim: &str,
        allowed_groups: Vec<String>,
        admin_group: &str,
        label: &str,
    ) -> Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("deplex/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            issuer: issuer.to_string(),
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
            scopes: scopes.to_string(),
            redirect_uri: redirect_uri.to_string(),
            groups_claim: groups_claim.to_string(),
            allowed_groups,
            admin_group: admin_group.to_string(),
            label: label.to_string(),
            discovery: RwLock::new(None),
            jwks: RwLock::new(None),
        })
    }

    /// Issuerin molemmat kirjoitusasut (kauttaviivalla ja ilman): tokenin `iss`-väite on
    /// merkilleen palvelimen oma issuer, joka voi erota asetuksen muodosta vain loppukauttaviivassa.
    fn issuer_forms(&self) -> Vec<String> {
        let base = self.issuer.trim_end_matches('/').to_string();
        vec![format!("{base}/"), base]
    }

    pub async fn discovery(&self) -> Result<Discovery> {
        if let Some((d, at)) = self.discovery.read().await.as_ref() {
            if at.elapsed() < DISCOVERY_TTL {
                return Ok(d.clone());
            }
        }
        // Standardi (OIDC Discovery 1.0 §4): issuer ilman loppukauttaviivaa + /.well-known/openid-configuration.
        // Authentikin issuer päättyy kauttaviivaan, Keycloakin, Pocket ID:n ja Authelian ei — molemmat kelpaavat.
        let url = format!("{}/.well-known/openid-configuration", self.issuer.trim_end_matches('/'));
        let d: Discovery = self
            .http
            .get(&url)
            .send()
            .await
            .context("OIDC-palvelimen discovery-pyyntö")?
            .error_for_status()
            .context("OIDC-palvelimen discovery")?
            .json()
            .await
            .context("discovery-vastaus")?;
        if d.issuer.trim_end_matches('/') != self.issuer.trim_end_matches('/') {
            bail!("discoveryn issuer {:?} ei vastaa asetusta {:?}", d.issuer, self.issuer);
        }
        *self.discovery.write().await = Some((d.clone(), Instant::now()));
        Ok(d)
    }

    async fn jwks(&self, force: bool) -> Result<JwkSet> {
        if let Some((set, at)) = self.jwks.read().await.as_ref() {
            let fresh = at.elapsed() < JWKS_TTL;
            let may_refresh = at.elapsed() > JWKS_MIN_REFRESH;
            if fresh && !(force && may_refresh) {
                return Ok(set.clone());
            }
        }
        let d = self.discovery().await?;
        let set: JwkSet = self
            .http
            .get(&d.jwks_uri)
            .send()
            .await
            .context("JWKS-pyyntö")?
            .error_for_status()
            .context("JWKS")?
            .json()
            .await
            .context("JWKS-vastaus")?;
        *self.jwks.write().await = Some((set.clone(), Instant::now()));
        Ok(set)
    }

    /// Allekirjoitusavain ja -algoritmi tokenin otsakkeesta. Vain epäsymmetriset algoritmit kelpaavat (RSA, RSA-PSS,
    /// ECDSA, EdDSA): HS*-algoritmeilla asiakkaan salaisuus olisi allekirjoitusavain, ja `none` ei allekirjoita.
    async fn key_for(&self, token: &str) -> Result<(DecodingKey, Algorithm)> {
        let header = decode_header(token).context("tokenin otsake")?;
        if !ALLOWED_ALGS.contains(&header.alg) {
            bail!("odottamaton allekirjoitusalgoritmi {:?}", header.alg);
        }
        let mut set = self.jwks(false).await?;
        let jwk = match header.kid.as_deref() {
            Some(kid) => {
                if set.find(kid).is_none() {
                    // Avain on voinut vaihtua: haetaan kerran uudelleen.
                    set = self.jwks(true).await?;
                }
                set.find(kid).cloned().ok_or_else(|| anyhow!("tuntematon avain {kid}"))?
            }
            // Ilman kid:tä kelpaa vain avainjoukon ainoa avain (osa palvelimista jättää kid:n pois).
            None => match set.keys.as_slice() {
                [only] => only.clone(),
                _ => bail!("tokenista puuttuu kid, ja avaimia on {}", set.keys.len()),
            },
        };
        Ok((DecodingKey::from_jwk(&jwk).context("JWK")?, header.alg))
    }

    pub fn authorize_url(&self, d: &Discovery, p: AuthorizeParams<'_>) -> Result<String> {
        let mut url = Url::parse(&d.authorization_endpoint).context("authorization_endpoint")?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("response_type", "code")
                .append_pair("client_id", &self.client_id)
                .append_pair("redirect_uri", &self.redirect_uri)
                .append_pair("scope", &self.scopes)
                .append_pair("state", p.state)
                .append_pair("nonce", p.nonce)
                .append_pair("code_challenge", p.code_challenge)
                .append_pair("code_challenge_method", "S256");
            if p.reauth {
                q.append_pair("prompt", "login").append_pair("max_age", "0");
            }
        }
        Ok(url.into())
    }

    /// Vaihtaa koodin tokeneiksi ja palauttaa validoidun id_tokenin väitteet.
    pub async fn exchange(&self, code: &str, verifier: &str, nonce: &str) -> Result<IdClaims> {
        let d = self.discovery().await?;
        let resp = self
            .http
            .post(&d.token_endpoint);
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.redirect_uri.as_str()),
            ("code_verifier", verifier),
        ];
        let resp = if uses_post_auth(&d) {
            form.push(("client_id", &self.client_id));
            form.push(("client_secret", &self.client_secret));
            resp
        } else {
            resp.basic_auth(&self.client_id, Some(&self.client_secret))
        };
        let resp = resp
            .form(&form)
            .send()
            .await
            .context("token-pyyntö")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let code = resp.json::<TokenError>().await.map(|e| e.error).unwrap_or_default();
            bail!("token-pyyntö hylättiin: {status} {code}");
        }
        let tokens: TokenResponse = resp.json().await.context("token-vastaus")?;
        let claims = self.validate_id_token(&tokens.id_token).await?;
        match claims.nonce.as_deref() {
            Some(n) if crate::crypto::ct_eq(n.as_bytes(), nonce.as_bytes()) => Ok(claims),
            _ => bail!("id_tokenin nonce ei täsmää"),
        }
    }

    async fn validate_id_token(&self, token: &str) -> Result<IdClaims> {
        let (key, alg) = self.key_for(token).await?;
        let mut v = Validation::new(alg);
        v.set_issuer(&self.issuer_forms());
        v.set_audience(&[&self.client_id]);
        v.set_required_spec_claims(&["exp", "iat", "iss", "aud", "sub"]);
        v.leeway = 60;
        let raw = decode::<serde_json::Value>(token, &key, &v).context("id_tokenin validointi")?.claims;
        let mut claims: IdClaims = serde_json::from_value(raw.clone()).context("id_tokenin väitteet")?;
        claims.groups = groups_from(&raw, &self.groups_claim);
        Ok(claims)
    }

    /// Back-channel logout -token (OpenID Connect Back-Channel Logout 1.0).
    pub async fn validate_logout_token(&self, token: &str) -> Result<LogoutClaims> {
        let (key, alg) = self.key_for(token).await?;
        let mut v = Validation::new(alg);
        v.set_issuer(&self.issuer_forms());
        v.set_audience(&[&self.client_id]);
        v.set_required_spec_claims(&["iss", "aud"]);
        v.validate_exp = false;
        v.leeway = 60;
        let claims = decode::<LogoutClaims>(token, &key, &v).context("logout_tokenin validointi")?.claims;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        if (now - claims.iat).abs() > 600 {
            bail!("logout_token on liian vanha tai tulevaisuudessa");
        }
        if claims.nonce.is_some() {
            bail!("logout_token ei saa sisältää noncea");
        }
        if claims.events.get(BACKCHANNEL_EVENT).is_none() {
            bail!("logout_tokenista puuttuu backchannel-logout-tapahtuma");
        }
        if claims.sid.is_none() && claims.sub.is_none() {
            bail!("logout_tokenista puuttuu sekä sid että sub");
        }
        Ok(claims)
    }
}

/// `client_secret_post`, jos palvelin ilmoittaa vain sen; muuten `client_secret_basic` (standardin oletus).
fn uses_post_auth(d: &Discovery) -> bool {
    match &d.token_endpoint_auth_methods_supported {
        Some(m) => !m.iter().any(|x| x == "client_secret_basic") && m.iter().any(|x| x == "client_secret_post"),
        None => false,
    }
}

/// Ryhmät väitteestä `path` (pisteet erottavat sisäkkäiset kentät). Lista merkkijonoja → sellaisenaan, yksi
/// merkkijono → yksi ryhmä, olio → sen avaimet (esim. Zitadelin roolit). Puuttuva tai muu muoto → ei ryhmiä.
pub fn groups_from(claims: &serde_json::Value, path: &str) -> Vec<String> {
    use serde_json::Value;
    // Ensin koko nimi sellaisenaan (väitteen nimessä voi olla pisteitä, esim. URN), sitten polkuna.
    let found = claims.get(path).or_else(|| path.split('.').try_fold(claims, |v, k| v.get(k)));
    match found {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        Some(Value::String(g)) => vec![g.clone()],
        Some(Value::Object(o)) => o.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ryhmat_eri_palvelimilta() {
        let c = json!({
            "groups": ["role-admin", 5],
            "realm_access": { "roles": ["role-user"] },
            "urn:zitadel:iam:org:project:roles": { "role-admin": { "1": "x" } },
            "role": "role-user"
        });
        assert_eq!(groups_from(&c, "groups"), vec!["role-admin"]);
        assert_eq!(groups_from(&c, "realm_access.roles"), vec!["role-user"]);
        assert_eq!(groups_from(&c, "urn:zitadel:iam:org:project:roles"), vec!["role-admin"]);
        assert_eq!(groups_from(&c, "role"), vec!["role-user"]);
        assert!(groups_from(&c, "puuttuu.kokonaan").is_empty());
    }

    #[test]
    fn asiakkaan_tunnistustapa() {
        let mut d = Discovery {
            issuer: String::new(),
            authorization_endpoint: String::new(),
            token_endpoint: String::new(),
            jwks_uri: String::new(),
            end_session_endpoint: None,
            token_endpoint_auth_methods_supported: None,
        };
        assert!(!uses_post_auth(&d));
        d.token_endpoint_auth_methods_supported = Some(vec!["client_secret_post".into()]);
        assert!(uses_post_auth(&d));
        d.token_endpoint_auth_methods_supported = Some(vec!["client_secret_post".into(), "client_secret_basic".into()]);
        assert!(!uses_post_auth(&d));
    }
}
