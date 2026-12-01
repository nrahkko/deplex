//! OpenID Connect -asiakas (Authentik). Selain ei koskaan näe tokeneita:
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
const BACKCHANNEL_EVENT: &str = "http://schemas.openid.net/event/backchannel-logout";

#[derive(Clone, Debug, Deserialize)]
pub struct Discovery {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub end_session_endpoint: Option<String>,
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
    #[serde(default)]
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
    pub fn new(issuer: &str, client_id: &str, client_secret: &str, scopes: &str, redirect_uri: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("media-ydin/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            issuer: issuer.to_string(),
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
            scopes: scopes.to_string(),
            redirect_uri: redirect_uri.to_string(),
            discovery: RwLock::new(None),
            jwks: RwLock::new(None),
        })
    }

    pub async fn discovery(&self) -> Result<Discovery> {
        if let Some((d, at)) = self.discovery.read().await.as_ref() {
            if at.elapsed() < DISCOVERY_TTL {
                return Ok(d.clone());
            }
        }
        let url = format!("{}.well-known/openid-configuration", self.issuer);
        let d: Discovery = self
            .http
            .get(&url)
            .send()
            .await
            .context("Authentikin discovery-pyyntö")?
            .error_for_status()
            .context("Authentikin discovery")?
            .json()
            .await
            .context("discovery-vastaus")?;
        if d.issuer != self.issuer {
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

    async fn key_for(&self, token: &str) -> Result<DecodingKey> {
        let header = decode_header(token).context("tokenin otsake")?;
        if header.alg != Algorithm::RS256 {
            bail!("odottamaton allekirjoitusalgoritmi {:?}", header.alg);
        }
        let kid = header.kid.ok_or_else(|| anyhow!("tokenista puuttuu kid"))?;
        let mut set = self.jwks(false).await?;
        if set.find(&kid).is_none() {
            // Avain on voinut vaihtua: haetaan kerran uudelleen.
            set = self.jwks(true).await?;
        }
        let jwk = set.find(&kid).ok_or_else(|| anyhow!("tuntematon avain {kid}"))?;
        DecodingKey::from_jwk(jwk).context("JWK")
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
            .post(&d.token_endpoint)
            .basic_auth(&self.client_id, Some(&self.client_secret))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &self.redirect_uri),
                ("code_verifier", verifier),
            ])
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
        let key = self.key_for(token).await?;
        let mut v = Validation::new(Algorithm::RS256);
        v.set_issuer(&[&self.issuer]);
        v.set_audience(&[&self.client_id]);
        v.set_required_spec_claims(&["exp", "iat", "iss", "aud", "sub"]);
        v.leeway = 60;
        let data = decode::<IdClaims>(token, &key, &v).context("id_tokenin validointi")?;
        Ok(data.claims)
    }

    /// Back-channel logout -token (OpenID Connect Back-Channel Logout 1.0).
    pub async fn validate_logout_token(&self, token: &str) -> Result<LogoutClaims> {
        let key = self.key_for(token).await?;
        let mut v = Validation::new(Algorithm::RS256);
        v.set_issuer(&[&self.issuer]);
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
