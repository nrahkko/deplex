//! Henkilösivut (1.2, päätös 3.12.2026).
//!
//! Henkilön kuva, syntymävuosi, syntymäpaikka, esittely sekä henkilön elokuvat ja sarjat omassa
//! kirjastossa rooleineen. Kaikki haetaan profiilin omalla Jellyfin-tunnuksella, joten ikärajat ja
//! piilotetut kirjastot pätevät: lapsiprofiili ei näe henkilön aikuisille tarkoitettuja nimikkeitä.
//! Haku löytää henkilöt, mutta vain ne, joilla on vähintään yksi profiilille näkyvä nimike.

use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path, State},
};
use reqwest::Method;
use serde_json::{Value, json};

use crate::{
    auth::session::Viewer,
    error::{AppError, AppResult},
    media::{IMAGE_TYPES, LIST_FIELDS, call, check_id, img, map_item, str_of, uid},
    state::AppState,
    versiot::{self, norm},
};

const NIMIKKEITA_MAX: u32 = 300;
const ESITTELY_MAX: usize = 4000;
/// Haun henkilöt: Jellyfinistä ehdokkaita, joista näytetään enintään tämä määrä.
const HAKU_EHDOKKAAT: usize = 20;
const HAKU_MAX: usize = 8;

fn vuosi(v: &Value, key: &str) -> Option<i64> {
    v.get(key).and_then(Value::as_str).and_then(|d| d.get(..4)).and_then(|y| y.parse().ok())
}

/// Henkilön tehtävät nimikkeessä (Actor, Director …) ja rooli (hahmo), Jellyfinin People-listasta.
pub fn tehtavat(item: &Value, henkilo: &str) -> (Vec<String>, Option<String>) {
    let mut tyypit: Vec<String> = Vec::new();
    let mut rooli = None;
    for p in item.get("People").and_then(Value::as_array).into_iter().flatten() {
        if p.get("Id").and_then(Value::as_str).map(norm).as_deref() != Some(henkilo) {
            continue;
        }
        let t = p.get("Type").and_then(Value::as_str).unwrap_or("Unknown").to_string();
        if matches!(t.as_str(), "Actor" | "GuestStar") && rooli.is_none() {
            rooli = p.get("Role").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty()).map(str::to_string);
        }
        if !tyypit.contains(&t) {
            tyypit.push(t);
        }
    }
    (tyypit, rooli)
}

/// Henkilön tiedot käyttöliittymälle (`/Items/{id}` Person-kohteesta).
pub fn henkilo_json(p: &Value) -> Value {
    let id = str_of(p, "Id").unwrap_or("");
    let kuva = p.get("ImageTags").and_then(|t| t.get("Primary")).and_then(Value::as_str).map(|t| img(id, "Primary", t));
    let esittely = p.get("Overview").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        if s.chars().count() > ESITTELY_MAX { format!("{}…", s.chars().take(ESITTELY_MAX).collect::<String>()) } else { s.to_string() }
    });
    json!({
        "id": norm(id),
        "name": p.get("Name"),
        "image": kuva,
        "born": vuosi(p, "PremiereDate"),
        "died": vuosi(p, "EndDate"),
        "birthplace": p.get("ProductionLocations").and_then(Value::as_array).and_then(|a| a.first()).cloned(),
        "overview": esittely,
    })
}

/// `GET /api/people/{id}`: henkilö ja hänen profiilille näkyvät elokuvansa ja sarjansa (uusin ensin).
pub async fn henkilo(State(state): State<AppState>, v: Viewer, Path(id): Path<String>) -> AppResult<Json<Value>> {
    check_id(&id)?;
    let q = vec![uid(&v), ("fields", "Overview,ProductionLocations".to_string())];
    let p = call(&state, &v, Method::GET, &format!("/Items/{id}"), &q, None).await?;
    if p.get("Type").and_then(Value::as_str) != Some("Person") {
        return Err(AppError::NotFound);
    }
    let henkilo = norm(&id);
    let (vidx, vview) = state.versions.view(&state, &v).await;
    let mut fq = vec![
        uid(&v),
        ("personIds", id.clone()),
        ("recursive", "true".to_string()),
        ("includeItemTypes", "Movie,Series".to_string()),
        ("fields", format!("{LIST_FIELDS},People")),
        ("enableUserData", "true".to_string()),
        ("imageTypeLimit", "1".to_string()),
        ("enableImageTypes", IMAGE_TYPES.to_string()),
        ("sortBy", "ProductionYear,PremiereDate,SortName".to_string()),
        ("sortOrder", "Descending".to_string()),
        ("limit", NIMIKKEITA_MAX.to_string()),
    ];
    if let Some(x) = vview.exclude_param() {
        fq.push(("excludeItemIds", x));
    }
    let r = call(&state, &v, Method::GET, "/Items", &fq, None).await?;
    let lista: Vec<Value> = r
        .get("Items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|i| {
            let (tyypit, rooli) = tehtavat(i, &henkilo);
            let mut m = map_item(i);
            m["tehtavat"] = json!(tyypit);
            m["rooli"] = json!(rooli);
            m
        })
        .collect();
    let lista = versiot::dedupe(lista, &vidx, &vview, true);
    let mut out = henkilo_json(&p);
    out["items"] = json!(lista);
    Ok(Json(out))
}

/// Haun henkilöt: nimeä vastaavat henkilöt, joilla on vähintään yksi profiilille näkyvä elokuva tai sarja.
pub async fn hae(state: &AppState, v: &Viewer, term: &str) -> Vec<Value> {
    let q = vec![
        uid(v),
        ("searchTerm", term.to_string()),
        ("limit", HAKU_EHDOKKAAT.to_string()),
        ("enableImages", "true".to_string()),
        ("imageTypeLimit", "1".to_string()),
        ("enableImageTypes", "Primary".to_string()),
    ];
    let ehdokkaat = match call(state, v, Method::GET, "/Persons", &q, None).await {
        Ok(r) => r.get("Items").and_then(Value::as_array).cloned().unwrap_or_default(),
        Err(e) => {
            tracing::debug!(virhe = %e, "henkilöhaku epäonnistui");
            return Vec::new();
        }
    };
    let ids: Vec<String> = ehdokkaat.iter().filter_map(|p| str_of(p, "Id")).map(str::to_string).collect();
    if ids.is_empty() {
        return Vec::new();
    }
    // Yksi kysely: profiilille näkyvät nimikkeet, joissa joku ehdokkaista on mukana.
    let nq = vec![
        uid(v),
        ("personIds", ids.join(",")),
        ("recursive", "true".to_string()),
        ("includeItemTypes", "Movie,Series".to_string()),
        ("fields", "People".to_string()),
        ("enableImages", "false".to_string()),
        ("enableUserData", "false".to_string()),
        ("limit", "500".to_string()),
    ];
    let nakyvat: HashSet<String> = match call(state, v, Method::GET, "/Items", &nq, None).await {
        Ok(r) => r
            .get("Items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|i| i.get("People").and_then(Value::as_array).cloned().unwrap_or_default())
            .filter_map(|p| p.get("Id").and_then(Value::as_str).map(norm))
            .collect(),
        Err(e) => {
            tracing::debug!(virhe = %e, "henkilöhaun näkyvyys epäonnistui");
            return Vec::new();
        }
    };
    ehdokkaat
        .iter()
        .filter(|p| str_of(p, "Id").map(norm).is_some_and(|i| nakyvat.contains(&i)))
        .take(HAKU_MAX)
        .map(|p| {
            let id = str_of(p, "Id").unwrap_or("");
            json!({
                "id": norm(id),
                "name": p.get("Name"),
                "image": p.get("ImageTags").and_then(|t| t.get("Primary")).and_then(Value::as_str).map(|t| img(id, "Primary", t)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tehtavat_ja_rooli() {
        let i = json!({ "People": [
            { "Id": "AA", "Type": "Director" },
            { "Id": "bb", "Type": "Actor", "Role": "Pääosa" },
            { "Id": "aa", "Type": "Actor", "Role": " Itse " },
            { "Id": "aa", "Type": "Writer" },
            { "Id": "aa", "Type": "Actor", "Role": "Toinen" }
        ]});
        assert_eq!(tehtavat(&i, "aa"), (vec!["Director".to_string(), "Actor".into(), "Writer".into()], Some("Itse".into())));
        assert_eq!(tehtavat(&i, "cc"), (vec![], None));
        assert_eq!(tehtavat(&json!({}), "aa"), (vec![], None));
    }

    #[test]
    fn henkilon_tiedot() {
        let p = json!({ "Id": "AB12", "Name": "Testi", "ImageTags": { "Primary": "t1" }, "PremiereDate": "1970-05-01T00:00:00Z",
                        "ProductionLocations": ["Inari, Suomi"], "Overview": "  Esittely.  " });
        let j = henkilo_json(&p);
        assert_eq!(j["id"], "ab12");
        assert_eq!(j["born"], 1970);
        assert_eq!(j["died"], Value::Null);
        assert_eq!(j["birthplace"], "Inari, Suomi");
        assert_eq!(j["overview"], "Esittely.");
        assert_eq!(j["image"], "/img/AB12/Primary?tag=t1");
        assert_eq!(henkilo_json(&json!({ "Id": "x", "Overview": "" }))["overview"], Value::Null);
    }
}
