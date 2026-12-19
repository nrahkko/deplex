//! 1.5.2: sama sarja useassa kirjastokansiossa yhdeksi sarjaksi.
//!
//! Jellyfin tekee jokaisesta kansiosta oman sarjansa: esim. Rings of Powerin kausi 2 on levyllä
//! sarjat-3 ja kaudet 1 ja 3 Sonarrin kansiossa sarjat-1 (5.12.2026: 40 sarjaa). Listoilla näkyy
//! eniten jaksoja sisältävä kopio (`versiot`), ja sarjan sivulla kaudet ja jaksot kootaan kaikista
//! kopioista. Sama kausi kahdessa kopiossa = yksi kausi, jonka jaksot yhdistetään; sama jakso
//! kahdesti = se, jota profiili on katsonut, muuten ensisijaisen kopion. Tiedostoihin ei kosketa.

use std::collections::HashMap;

use futures_util::future::join_all;
use reqwest::Method;
use serde_json::{Value, json};

use crate::{
    auth::session::Viewer,
    error::AppResult,
    media::{self, call},
    state::AppState,
    versiot::norm,
};

/// Sarjan profiilille näkyvät kopiot (ensisijainen ensin); alle kaksi = ei yhdistetä.
pub async fn jasenet(state: &AppState, v: &Viewer, id: &str) -> Vec<String> {
    let (idx, view) = state.versions.view(state, v).await;
    view.sarjan_jasenet(&idx, id)
}

fn luku(i: &Value, k: &str) -> Option<i64> {
    i.get(k).and_then(Value::as_i64)
}

fn tunnus(i: &Value) -> String {
    i.get("Id").and_then(Value::as_str).map(norm).unwrap_or_default()
}

/// Kaudet kopioista (`listat` ensisijaisesta alkaen): sama kausinumero kerran, edustajana se,
/// jossa on eniten jaksoja (tasatilanteessa ensisijainen). Järjestys kausinumeron mukaan.
pub fn yhdista_kaudet(listat: Vec<Vec<Value>>) -> Vec<Value> {
    let mut nro: HashMap<i64, usize> = HashMap::new();
    let mut out: Vec<Value> = Vec::new();
    for lista in listat {
        for k in lista {
            match luku(&k, "IndexNumber") {
                Some(n) => match nro.get(&n) {
                    Some(&pos) => {
                        if luku(&k, "ChildCount").unwrap_or(0) > luku(&out[pos], "ChildCount").unwrap_or(0) {
                            out[pos] = k;
                        }
                    }
                    None => {
                        nro.insert(n, out.len());
                        out.push(k);
                    }
                },
                None => out.push(k),
            }
        }
    }
    out.sort_by_key(|k| luku(k, "IndexNumber").unwrap_or(i64::MAX));
    out
}

fn katsottu(i: &Value) -> bool {
    let u = &i["UserData"];
    u.get("Played").and_then(Value::as_bool).unwrap_or(false) || luku(u, "PlaybackPositionTicks").unwrap_or(0) > 0
}

/// Jaksot kopioista: sama (kausi, jakso) kerran. Profiilin katsoma tai kesken oleva kopio voittaa,
/// muuten ensisijaisen kopion. Järjestys kauden ja jakson mukaan; numerottomat loppuun.
pub fn yhdista_jaksot(listat: Vec<Vec<Value>>) -> Vec<Value> {
    let mut avain: HashMap<(i64, i64), usize> = HashMap::new();
    let mut out: Vec<Value> = Vec::new();
    for lista in listat {
        for j in lista {
            let k = luku(&j, "IndexNumber").map(|e| (luku(&j, "ParentIndexNumber").unwrap_or(-1), e));
            match k.and_then(|k| avain.get(&k).copied().map(|p| (k, p))) {
                Some((_, pos)) => {
                    if katsottu(&j) && !katsottu(&out[pos]) {
                        out[pos] = j;
                    }
                }
                None => {
                    if let Some(k) = k {
                        avain.insert(k, out.len());
                    }
                    out.push(j);
                }
            }
        }
    }
    out.sort_by_key(|j| match luku(j, "IndexNumber") {
        Some(e) => (0, luku(j, "ParentIndexNumber").unwrap_or(-1), e),
        None => (1, 0, 0),
    });
    out
}

fn kohteet(r: &Value) -> Vec<Value> {
    r.get("Items").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Kaikkien kopioiden kaudet raakamuodossa (virheellinen kopio ohitetaan; kaikki virheellisiä = virhe).
async fn kaudet_raaka(state: &AppState, v: &Viewer, jasenet: &[String], q: &[(&'static str, String)]) -> AppResult<Vec<(String, Vec<Value>)>> {
    let tulokset = join_all(jasenet.iter().map(|m| async move {
        let polku = format!("/Shows/{m}/Seasons");
        call(state, v, Method::GET, &polku, q, None).await
    }))
    .await;
    let mut ok = Vec::new();
    let mut virhe = None;
    for (m, t) in jasenet.iter().zip(tulokset) {
        match t {
            Ok(r) => ok.push((m.clone(), kohteet(&r))),
            Err(e) => virhe = Some(e),
        }
    }
    match (ok.is_empty(), virhe) {
        (true, Some(e)) => Err(e),
        _ => Ok(ok),
    }
}

/// Sarjan sivun kaudet yhdistettyinä (rajapinnan muodossa).
pub async fn kaudet(state: &AppState, v: &Viewer, jasenet: &[String], q: &[(&'static str, String)]) -> AppResult<Value> {
    let listat = kaudet_raaka(state, v, jasenet, q).await?.into_iter().map(|(_, l)| l).collect();
    Ok(json!({ "items": media::items_of(&json!({ "Items": yhdista_kaudet(listat) })) }))
}

/// Jaksot kaikista kopioista raakamuodossa. `kausi` = valitun kauden tunniste: silloin vain sen
/// numeroiset kaudet (kaikista kopioista).
pub async fn jaksot_raaka(
    state: &AppState,
    v: &Viewer,
    jasenet: &[String],
    kausi: Option<&str>,
    q: &[(&'static str, String)],
) -> AppResult<Vec<Value>> {
    // Haettavat (sarja, kausi?) -parit.
    let mut haut: Vec<(String, Option<String>)> = Vec::new();
    match kausi {
        None => haut.extend(jasenet.iter().map(|m| (m.clone(), None))),
        Some(sid) => {
            let kq = vec![media::uid(v), ("enableUserData", "false".to_string())];
            let listat = kaudet_raaka(state, v, jasenet, &kq).await?;
            let s = norm(sid);
            let numero = listat.iter().flat_map(|(_, l)| l).find(|k| tunnus(k) == s).map(|k| luku(k, "IndexNumber"));
            match numero {
                // Tuntematon kausi: haetaan sellaisenaan ensisijaisesta (kuten ennen).
                None => haut.push((jasenet[0].clone(), Some(sid.to_string()))),
                Some(n) => {
                    for (m, lista) in &listat {
                        for k in lista {
                            if tunnus(k) == s || (n.is_some() && luku(k, "IndexNumber") == n) {
                                if let Some(id) = k.get("Id").and_then(Value::as_str) {
                                    haut.push((m.clone(), Some(id.to_string())));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let tulokset = join_all(haut.iter().map(|(m, k)| {
        let mut q = q.to_vec();
        if let Some(k) = k {
            q.push(("seasonId", k.clone()));
        }
        async move { call(state, v, Method::GET, &format!("/Shows/{m}/Episodes"), &q, None).await }
    }))
    .await;
    let mut listat = Vec::new();
    let mut virhe = None;
    for t in tulokset {
        match t {
            Ok(r) => listat.push(kohteet(&r)),
            Err(e) => virhe = Some(e),
        }
    }
    if listat.is_empty() {
        if let Some(e) = virhe {
            return Err(e);
        }
    }
    Ok(yhdista_jaksot(listat))
}

/// Seuraava jakso yhdistetystä listasta: nykyisen (tunniste tai sama kausi ja jakso) jälkeinen.
pub fn seuraava(jaksot: &[Value], nykyinen: &Value) -> Option<Value> {
    let pos = kohta(jaksot, nykyinen)?;
    jaksot.get(pos + 1).cloned()
}

/// 0.41.0: edellinen jakso (soittimen Edellinen jakso -painike).
pub fn edellinen(jaksot: &[Value], nykyinen: &Value) -> Option<Value> {
    let pos = kohta(jaksot, nykyinen)?;
    pos.checked_sub(1).and_then(|p| jaksot.get(p)).cloned()
}

fn kohta(jaksot: &[Value], nykyinen: &Value) -> Option<usize> {
    let id = tunnus(nykyinen);
    let avain = luku(nykyinen, "IndexNumber").map(|e| (luku(nykyinen, "ParentIndexNumber").unwrap_or(-1), e));
    jaksot.iter().position(|j| {
        tunnus(j) == id || (avain.is_some() && luku(j, "IndexNumber").map(|e| (luku(j, "ParentIndexNumber").unwrap_or(-1), e)) == avain)
    })
}

/// Seuraavaksi-rivi: saman sarjan kopioista vain ensimmäinen jakso (Jellyfin laskee jokaiselle
/// kopiolle oman seuraavan jaksonsa).
pub fn karsi_samat_sarjat(items: Vec<Value>, idx: &crate::versiot::Index) -> Vec<Value> {
    let mut nahty = std::collections::HashSet::new();
    items
        .into_iter()
        .filter(|i| {
            let s = i.get("SeriesId").and_then(Value::as_str).map(norm).unwrap_or_default();
            match idx.sarja_of.get(&s) {
                Some(g) => nahty.insert(*g),
                None => true,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(id: &str, n: i64, lapsia: i64) -> Value {
        json!({ "Id": id, "IndexNumber": n, "ChildCount": lapsia })
    }
    fn j(id: &str, s: i64, e: i64, katsottu: bool) -> Value {
        json!({ "Id": id, "ParentIndexNumber": s, "IndexNumber": e, "UserData": { "Played": katsottu } })
    }

    #[test]
    fn kaudet_yhdistyvat_numeron_mukaan() {
        // Ensisijainen: K1 (6 jaksoa), K2 (2), K3 (4); toinen: K2 (8).
        let a = vec![k("a1", 1, 6), k("a2", 2, 2), k("a3", 3, 4)];
        let b = vec![k("b2", 2, 8)];
        let u = yhdista_kaudet(vec![a, b]);
        let ids: Vec<&str> = u.iter().map(|x| x["Id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["a1", "b2", "a3"], "täydempi kausi 2 edustaa");
        // Tasatilanteessa ensisijainen.
        let u = yhdista_kaudet(vec![vec![k("a2", 2, 3)], vec![k("b2", 2, 3), k("b0", 0, 1)]]);
        let ids: Vec<&str> = u.iter().map(|x| x["Id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["b0", "a2"]);
    }

    #[test]
    fn jaksot_yhdistyvat_ja_katsottu_voittaa() {
        let a = vec![j("a21", 2, 1, false), j("a28", 2, 8, false)];
        let b = vec![j("b21", 2, 1, true), j("b22", 2, 2, false), j("b28", 2, 8, false)];
        let u = yhdista_jaksot(vec![a, b]);
        let ids: Vec<&str> = u.iter().map(|x| x["Id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["b21", "b22", "a28"]);
        // Numeroton jakso säilyy loppuun.
        let u = yhdista_jaksot(vec![vec![json!({"Id": "x"}), j("a1", 1, 1, false)]]);
        assert_eq!(u[0]["Id"], "a1");
        assert_eq!(u[1]["Id"], "x");
    }

    #[test]
    fn seuraava_jakso_kopioiden_yli() {
        let lista = yhdista_jaksot(vec![vec![j("a11", 1, 1, false), j("a13", 1, 3, false)], vec![j("b12", 1, 2, false), j("b13", 1, 3, false)]]);
        // Nykyinen on pudotettu kopio b13 → sama kausi ja jakso löytyy.
        assert_eq!(seuraava(&lista, &j("a11", 1, 1, false)).unwrap()["Id"], "b12");
        assert_eq!(seuraava(&lista, &j("b12", 1, 2, false)).unwrap()["Id"], "a13");
        assert!(seuraava(&lista, &j("b13", 1, 3, false)).is_none());
    }
}
