// Deplex-työpöytäsovellus (0.22.0 Linux, 0.24.0 Mac ja Windows). Avaa Deplex-palvelimen oman käyttöliittymän ikkunaan ja toistaa videot
// mpv:llä. Palvelimen sivu saa vain mpv-komennot (ajon aikana lisätty lupa, vain palvelimen osoitteelle), ja
// komennot hyväksyvät vain saman palvelimen osoitteet. Salasanoja tai evästeitä sovellus ei käsittele: kirjautuminen
// on palvelimen oma, ja istunto säilyy WebKitin omassa tallennuksessa.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod jarjestelma;
mod lataukset;
mod mpv;
mod paivitys;
mod tv;
mod upotus;
#[cfg(target_os = "linux")]
mod webkit_linux;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::ipc::CapabilityBuilder;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use url::Url;

const VERSIO: &str = env!("CARGO_PKG_VERSION");

/// Sovelluksen versio. Testi (vain debug-käännös) voi esittää vanhempaa versiota (`DEPLEX_TESTI_VERSIO`), jotta
/// päivitysilmoitus ja päivitys voidaan kokeilla saman version palvelinta vasten.
fn oma_versio() -> String {
    std::env::var("DEPLEX_TESTI_VERSIO").ok().filter(|_| cfg!(debug_assertions)).unwrap_or_else(|| VERSIO.to_string())
}

#[derive(Default, Serialize, Deserialize)]
struct Asetukset {
    palvelin: Option<String>,
    /// 0.40.0: työpöytäilmoitukset (oletus päällä).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ilmoitukset: Option<bool>,
    /// 0.40.0: ikkunan sulkeminen pienentää ilmoitusalueelle (oletus pois; latausten aikana aina, jos alue näkyy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    taustalle: Option<bool>,
}

/// 0.40.0: työpöydän asetukset sivulle (Asetukset → Tämä laite).
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
struct TyopoytaAsetukset {
    ilmoitukset: bool,
    taustalle: bool,
    /// Näkyykö ilmoitusalue tällä työpöydällä (vain luku).
    #[serde(default)]
    ilmoitusalue: bool,
}

struct Sovellus {
    palvelin: Mutex<Option<Url>>,
    mpv: Mutex<mpv::Mpv>,
    tv: tv::Tila,
    /// 0.29.0: offline-lataukset (sovelluksen omassa kansiossa).
    lataukset: Arc<lataukset::Lataukset>,
    /// 0.31.0: päivityksen vaihe ("", "ladataan", "asennetaan", "jarjestelma", "virhe: …").
    paivitys: Mutex<String>,
    /// 0.34.0: mpv sovelluksen omassa ikkunassa (Linux, libmpv). `None` muualla tai ilman libmpv:tä.
    #[cfg(target_os = "linux")]
    upotus: Option<Arc<upotus::Upotus>>,
    /// 0.40.0: ilmoitusalueen kuvake luotiin (kirjasto löytyi).
    ilmoitusalue: std::sync::atomic::AtomicBool,
    /// 0.40.0: sivun ilmoitusten tahti (enintään 6 minuutissa).
    ilmoitusajat: Mutex<std::collections::VecDeque<std::time::Instant>>,
}

impl Sovellus {
    #[cfg(target_os = "linux")]
    fn upotus(&self) -> Result<&upotus::Upotus, String> {
        self.upotus.as_deref().ok_or_else(|| "sovelluksen sisäinen toisto ei ole käytössä".to_string())
    }
    fn upotus_saatavilla(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.upotus.is_some();
        #[cfg(not(target_os = "linux"))]
        false
    }
}

/// Sovelluksen oma sivu: WebView2 (Windows) käyttää http://tauri.localhost, muut tauri://localhost.
fn oma_sivu(nimi: &str) -> Option<Url> {
    let pohja = if cfg!(windows) { "http://tauri.localhost/" } else { "tauri://localhost/" };
    Url::parse(pohja).ok()?.join(nimi).ok()
}

fn asetustiedosto(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("asetukset.json"))
}

fn lue_asetukset(app: &AppHandle) -> Asetukset {
    asetustiedosto(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn tallenna_asetukset(app: &AppHandle, a: &Asetukset) -> Result<(), String> {
    let p = asetustiedosto(app).ok_or("asetuskansio puuttuu")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, serde_json::to_vec_pretty(a).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Palvelimen osoite muotoon `https://isanta[:portti]/` (polku sallitaan, jos Deplex on alipolussa).
fn normalisoi(osoite: &str) -> Result<Url, String> {
    let s = osoite.trim();
    let s = if s.contains("://") { s.to_string() } else { format!("https://{s}") };
    let mut u = Url::parse(&s).map_err(|_| "virheellinen osoite".to_string())?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err("osoitteen pitää alkaa https:// tai http://".into());
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("osoitteessa ei saa olla tunnuksia".into());
    }
    u.set_query(None);
    u.set_fragment(None);
    if !u.path().ends_with('/') {
        let p = format!("{}/", u.path());
        u.set_path(&p);
    }
    Ok(u)
}

/// Sama palvelin: sama skeema, isäntä ja portti.
pub fn sama_palvelin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme() && a.host_str() == b.host_str() && a.port_or_known_default() == b.port_or_known_default()
}

fn alkuperä(u: &Url) -> String {
    u.origin().ascii_serialization()
}

#[tauri::command]
fn palvelin_hae(tila: State<'_, Sovellus>) -> Option<String> {
    tila.palvelin.lock().ok()?.as_ref().map(|u| u.to_string())
}

/// Tarkistaa, että osoitteessa vastaa Deplex (`GET api/config`: `appName` ja `version`), tallentaa sen ja
/// käynnistää sovelluksen uudelleen, jolloin palvelimen sivu saa luvat ja tunnisteen alusta asti.
#[tauri::command]
async fn palvelin_aseta(app: AppHandle, osoite: String) -> Result<(), String> {
    let u = normalisoi(&osoite)?;
    let config = u.join("api/config").map_err(|e| e.to_string())?;
    let (vastaus, lopullinen) = tauri::async_runtime::spawn_blocking(move || {
        // Uudelleenohjaukset seurataan (esim. http → https), ja tallennetaan lopullinen osoite: sovelluksen luvat ja
        // tunniste koskevat vain sitä alkuperää, jolla käyttöliittymä oikeasti toimii.
        let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(8)).redirects(5).build();
        let r = agent.get(config.as_str()).call().map_err(|e| e.to_string())?;
        let lopullinen = r.get_url().to_string();
        let json = r.into_json::<serde_json::Value>().map_err(|e| e.to_string())?;
        Ok::<_, String>((json, lopullinen))
    })
    .await
    .map_err(|e| e.to_string())??;
    if vastaus.get("version").and_then(|v| v.as_str()).is_none() || vastaus.get("appName").is_none() {
        return Err("vastaus ei ole Deplexin".into());
    }
    let palvelin = lopullinen.strip_suffix("api/config").map(normalisoi).transpose()?.unwrap_or(u);
    {
        // 0.40.0: muut asetukset säilyvät palvelinta vaihdettaessa.
        let mut a = lue_asetukset(&app);
        a.palvelin = Some(palvelin.to_string());
        tallenna_asetukset(&app, &a)?;
    }
    app.restart();
}

/// 0.25.0: Deplexin TV-sovelluksen asennus Android TV:hen (vain sovelluksen oma tv-ikkuna saa kutsua).
#[tauri::command]
async fn tv_asenna(app: AppHandle, osoite: String) -> Result<(), String> {
    let kohde = tv::osoite(&osoite)?;
    let kansio = app.path().app_config_dir().map_err(|e| e.to_string())?.join("adb");
    let valimuisti = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    let pohja = std::env::var("DEPLEX_TESTI_JULKAISUT").ok().filter(|_| cfg!(debug_assertions));
    let h = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let tila = &h.state::<Sovellus>().tv;
        if let Ok(mut v) = tila.vaihe.lock() {
            *v = "ladataan".into();
        }
        std::fs::create_dir_all(&valimuisti).map_err(|e| e.to_string())?;
        let apk = valimuisti.join(format!("deplex-tv-{VERSIO}.apk"));
        let pohja = pohja.unwrap_or_else(|| tv::JULKAISUT.to_string());
        let tulos = tv::hae_apk(&pohja, VERSIO, &apk)
            .and_then(|_| tv::adb_avain(&kansio))
            .and_then(|avain| tv::asenna(tila, kohde, &avain, &apk));
        let _ = std::fs::remove_file(&apk);
        if let Ok(mut v) = tila.vaihe.lock() {
            *v = if tulos.is_ok() { "valmis".into() } else { String::new() };
        }
        tulos
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn tv_tila(tila: State<'_, Sovellus>) -> String {
    tila.tv.vaihe.lock().map(|v| v.clone()).unwrap_or_default()
}

#[tauri::command]
fn tv_versio() -> &'static str {
    VERSIO
}

fn avaa_tv_ikkuna(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("tv") {
        let _ = w.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(app, "tv", WebviewUrl::App("tv.html".into()))
        .title("Deplex – TV")
        .inner_size(760.0, 760.0)
        .min_inner_size(560.0, 520.0)
        .build();
}

#[tauri::command]
fn mpv_toista(tila: State<'_, Sovellus>, toisto: mpv::Toisto) -> Result<(), String> {
    let palvelin = tila.palvelin.lock().map_err(|_| "lukko")?.clone().ok_or("palvelinta ei ole valittu")?;
    tila.mpv.lock().map_err(|_| "lukko")?.toista(&palvelin, toisto)
}

#[tauri::command]
fn mpv_tila(tila: State<'_, Sovellus>) -> Result<mpv::Tila, String> {
    Ok(tila.mpv.lock().map_err(|_| "lukko")?.tila())
}

/// 0.34.0: toisto sovelluksen omassa ikkunassa (Linux).
#[tauri::command]
fn upotus_toista(tila: State<'_, Sovellus>, toisto: mpv::Toisto) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let palvelin = tila.palvelin.lock().map_err(|_| "lukko")?.clone().ok_or("palvelinta ei ole valittu")?;
        tila.mpv.lock().map_err(|_| "lukko")?.lopeta();
        jarjestelma::aseta_tiedot(&toisto, &palvelin);
        tila.upotus()?.toista(&palvelin, &toisto)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (tila, toisto);
        Err("ei käytössä tällä käyttöjärjestelmällä".into())
    }
}

#[tauri::command]
fn upotus_tila(tila: State<'_, Sovellus>) -> Result<serde_json::Value, String> {
    #[cfg(target_os = "linux")]
    return serde_json::to_value(tila.upotus()?.tila()).map_err(|e| e.to_string());
    #[cfg(not(target_os = "linux"))]
    {
        let _ = tila;
        Err("ei käytössä tällä käyttöjärjestelmällä".into())
    }
}

#[tauri::command]
fn upotus_ohjaa(tila: State<'_, Sovellus>, komento: serde_json::Value) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let k: upotus::Komento = serde_json::from_value(komento).map_err(|_| "tuntematon komento".to_string())?;
        tila.upotus()?.ohjaa(k)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (tila, komento);
        Err("ei käytössä tällä käyttöjärjestelmällä".into())
    }
}

#[tauri::command]
fn upotus_lopeta(tila: State<'_, Sovellus>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        tila.upotus()?.lopeta();
        upotus::piirra_uudelleen();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = tila;
    Ok(())
}

/// 0.40.0: soitinpaneelin "seuraava" (seuraava jakso tuli tiedoksi toiston aikana).
#[tauri::command]
fn media_seuraava(voi: bool) {
    #[cfg(target_os = "linux")]
    jarjestelma::aseta_seuraava(voi);
    #[cfg(not(target_os = "linux"))]
    let _ = voi;
}

/// 0.40.0: näyttö päällä selaimen soittimen toistaessa (WebKitGTK:ssa ei ole Screen Wake Lockia).
#[tauri::command]
fn nayton_esto(app: AppHandle, paalla: bool) {
    #[cfg(target_os = "linux")]
    let _ = app.run_on_main_thread(move || jarjestelma::sivun_esto(paalla));
    #[cfg(not(target_os = "linux"))]
    let _ = (app, paalla);
}

/// 0.40.0: työpöytäilmoitus palvelimen sivulta (esim. tallenne valmis). Tahti rajattu, ja käyttäjä voi kytkeä
/// ilmoitukset pois (Asetukset → Tämä laite).
#[tauri::command]
fn ilmoita(app: AppHandle, tila: State<'_, Sovellus>, otsikko: String, teksti: String) -> Result<(), String> {
    if lue_asetukset(&app).ilmoitukset == Some(false) {
        return Ok(());
    }
    {
        let mut ajat = tila.ilmoitusajat.lock().map_err(|_| "lukko")?;
        let nyt = std::time::Instant::now();
        while ajat.front().is_some_and(|t| nyt.duration_since(*t).as_secs() >= 60) {
            ajat.pop_front();
        }
        if ajat.len() >= 6 {
            return Err("liikaa ilmoituksia".into());
        }
        ajat.push_back(nyt);
    }
    ilmoita_tyopoydalle(&app, otsikko, teksti);
    Ok(())
}

fn ilmoita_tyopoydalle(app: &AppHandle, otsikko: String, teksti: String) {
    #[cfg(target_os = "linux")]
    let _ = app.run_on_main_thread(move || jarjestelma::ilmoita(&otsikko, &teksti));
    #[cfg(not(target_os = "linux"))]
    let _ = (app, otsikko, teksti);
}

#[tauri::command]
fn tyopoyta_asetukset(app: AppHandle, tila: State<'_, Sovellus>) -> TyopoytaAsetukset {
    let a = lue_asetukset(&app);
    TyopoytaAsetukset {
        ilmoitukset: a.ilmoitukset.unwrap_or(true),
        taustalle: a.taustalle.unwrap_or(false),
        ilmoitusalue: tila.ilmoitusalue.load(std::sync::atomic::Ordering::Relaxed),
    }
}

#[tauri::command]
fn tyopoyta_asetukset_aseta(app: AppHandle, tila: State<'_, Sovellus>, asetukset: TyopoytaAsetukset) -> Result<TyopoytaAsetukset, String> {
    let mut a = lue_asetukset(&app);
    a.ilmoitukset = Some(asetukset.ilmoitukset);
    a.taustalle = Some(asetukset.taustalle);
    tallenna_asetukset(&app, &a)?;
    Ok(tyopoyta_asetukset(app, tila))
}

/// Valikon toiminnot (Mac/Windows-valikko, Linuxin ilmoitusalue ja 0.40.0:sta palvelimen sivu).
fn suorita_toiminto(app: &AppHandle, toiminto: &str) -> bool {
    match toiminto {
        "tv" => avaa_tv_ikkuna(app),
        "lataukset" => avaa_lataukset(app, false),
        "vaihda" | "lataa" | "koko" => {
            let Some(w) = app.get_webview_window("main") else { return false };
            match toiminto {
                "vaihda" => {
                    if let Some(u) = oma_sivu("index.html") {
                        let _ = w.navigate(u);
                    }
                }
                "lataa" => {
                    let _ = w.eval("location.reload()");
                }
                _ => {
                    let koko = w.is_fullscreen().unwrap_or(false);
                    let _ = w.set_fullscreen(!koko);
                }
            }
        }
        _ => return false,
    }
    true
}

/// 0.40.0: Linuxilla ei ole valikkoriviä (testaajan palaute: oudot ja turhat napit); sen toiminnot ovat palvelimen
/// sivulla (Asetukset → Tämä laite → Työpöytä) ja näppäimissä (F11, F5 / Ctrl+R).
#[tauri::command]
fn sovellus_toiminto(app: AppHandle, toiminto: String) -> Result<(), String> {
    if !matches!(toiminto.as_str(), "tv" | "lataukset" | "vaihda" | "lataa" | "koko") {
        return Err("tuntematon toiminto".into());
    }
    let a = app.clone();
    app.run_on_main_thread(move || {
        suorita_toiminto(&a, &toiminto);
    })
    .map_err(|e| e.to_string())
}

/// 0.34.0: koko näyttö toistosivulta (sama kuin valikon Koko näyttö).
#[tauri::command]
fn ikkuna_koko(app: AppHandle, paalla: bool) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("ikkunaa ei ole")?;
    w.set_fullscreen(paalla).map_err(|e| e.to_string())
}

#[tauri::command]
fn mpv_lopeta(tila: State<'_, Sovellus>) -> Result<(), String> {
    tila.mpv.lock().map_err(|_| "lukko")?.lopeta();
    Ok(())
}

#[tauri::command]
fn lataus_lisaa(tila: State<'_, Sovellus>, lataus: lataukset::Pyynto) -> Result<(), String> {
    let palvelin = tila.palvelin.lock().map_err(|_| "lukko")?.clone().ok_or("palvelinta ei ole valittu")?;
    tila.lataukset.lisaa(&palvelin, lataus)
}

#[tauri::command]
fn lataukset_lista(tila: State<'_, Sovellus>) -> lataukset::Lista {
    tila.lataukset.lista()
}

#[tauri::command]
fn lataus_pysayta(tila: State<'_, Sovellus>, avain: String) {
    tila.lataukset.pysayta(&avain);
}

#[tauri::command]
fn lataus_poista(tila: State<'_, Sovellus>, avain: String) -> Result<(), String> {
    tila.lataukset.poista(&avain)
}

#[tauri::command]
fn lataus_kohta(tila: State<'_, Sovellus>, avain: String, sekunnit: f64, loppu: bool) {
    tila.lataukset.kohta(&avain, sekunnit, loppu);
}

#[tauri::command]
fn lataus_synkronoitu(tila: State<'_, Sovellus>, avain: String) {
    tila.lataukset.synkronoitu(&avain);
}

/// Toistaa valmiin latauksen mpv:llä kansiosta, tallennetusta kohdasta.
#[tauri::command]
fn lataus_toista(tila: State<'_, Sovellus>, avain: String) -> Result<(), String> {
    let l = tila.lataukset.hae(&avain).filter(|l| l.tila == "valmis").ok_or("lataus ei ole valmis")?;
    let video = tila.lataukset.video(&l.avain);
    if !video.is_file() {
        return Err("tiedosto puuttuu".into());
    }
    let tekstit: Vec<PathBuf> = l.tekstit.iter().map(|t| tila.lataukset.kansio().join(&t.tiedosto)).filter(|p| p.is_file()).collect();
    let alku = if l.katsottu { 0.0 } else { l.kohta };
    tila.mpv.lock().map_err(|_| "lukko")?.toista_tiedosto(&video, &l.nimi, alku, &tekstit)
}

/// Sovelluksen oma Lataukset-sivu (myös ilman verkkoa).
#[tauri::command]
fn lataukset_avaa(app: AppHandle) {
    avaa_lataukset(&app, false);
}

/// Palvelimen sivu uudelleen (Lataukset-sivun "Yhdistä uudelleen").
#[tauri::command]
fn palvelin_avaa(app: AppHandle, tila: State<'_, Sovellus>) -> Result<(), String> {
    let palvelin = tila.palvelin.lock().map_err(|_| "lukko")?.clone().ok_or("palvelinta ei ole valittu")?;
    let w = app.get_webview_window("main").ok_or("ikkuna puuttuu")?;
    w.navigate(palvelin).map_err(|e| e.to_string())
}

fn avaa_lataukset(app: &AppHandle, offline: bool) {
    if let (Some(w), Some(u)) = (app.get_webview_window("main"), oma_sivu(if offline { "lataukset.html?offline=1" } else { "lataukset.html" })) {
        let _ = w.navigate(u);
    }
}

/// Käynnistyksessä: jos palvelin ei vastaa ja valmiita latauksia on, avataan Lataukset-sivu (matkalla).
fn tarkista_yhteys(app: AppHandle, palvelin: Url) {
    std::thread::spawn(move || {
        let agentti = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(6)).build();
        let ok = palvelin.join("api/config").ok().is_some_and(|u| agentti.request_url("GET", &u).call().is_ok());
        if ok {
            return;
        }
        let valmiita = app.try_state::<Sovellus>().map(|t| t.lataukset.lista().lataukset.iter().any(|l| l.tila == "valmis")).unwrap_or(false);
        if valmiita {
            avaa_lataukset(&app, true);
        }
    });
}

/// 0.31.0: päivitys palvelimen versioon käyttäjän painalluksesta (palvelimen sivu kysyy ensin, näyttää muutokset).
#[tauri::command]
async fn paivitys_asenna(app: AppHandle, versio: String) -> Result<(), String> {
    if paivitys::flatpak() {
        return Err("Flatpak-sovellus päivitetään Flatpakilla".into());
    }
    paivitys::sallittu(&versio, &oma_versio())?;
    let pohja = std::env::var("DEPLEX_TESTI_JULKAISUT").ok().filter(|_| cfg!(debug_assertions)).unwrap_or_else(|| tv::JULKAISUT.to_string());
    let kansio = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("paivitys");
    let h = app.clone();
    let aseta = move |h: &AppHandle, v: String| {
        if let Some(t) = h.try_state::<Sovellus>() {
            if let Ok(mut x) = t.paivitys.lock() {
                *x = v;
            }
        }
    };
    aseta(&app, "ladataan".into());
    let tulos = tauri::async_runtime::spawn_blocking(move || {
        let tapa = paivitys::tapa();
        let nimi = paivitys::tiedostonimi(&tapa, &versio);
        let tiedosto = paivitys::hae(&pohja, &versio, &nimi, &kansio)?;
        aseta(&h, "asennetaan".into());
        // Testi (vain debug-käännös): asennusta ei ajeta, tiedosto jää tarkistettavaksi.
        if cfg!(debug_assertions) && std::env::var_os("DEPLEX_TESTI_PAIVITYS_EI_ASENNETA").is_some() {
            return Ok(paivitys::Jatko::Jarjestelma);
        }
        if let Some(t) = h.try_state::<Sovellus>() {
            if let Ok(mut m) = t.mpv.lock() {
                m.lopeta();
            }
        }
        paivitys::asenna(&tapa, &tiedosto)
    })
    .await
    .map_err(|e| e.to_string())?;
    match tulos {
        Ok(paivitys::Jatko::Sulje) => {
            app.exit(0);
            Ok(())
        }
        Ok(paivitys::Jatko::Jarjestelma) => {
            aseta(&app, "jarjestelma".into());
            Ok(())
        }
        Err(e) => {
            aseta(&app, format!("virhe: {e}"));
            Err(e)
        }
    }
}

#[tauri::command]
fn paivitys_tila(tila: State<'_, Sovellus>) -> String {
    tila.paivitys.lock().map(|v| v.clone()).unwrap_or_default()
}

/// Palvelimen sivulle lisättävä tunniste (`window.deplexTyopoyta`), vain palvelimen omalla osoitteella.
/// 0.42.3 (Macin siirtymäkorjaus, Media 12.12.2026): Macin WebKit jättää kesken siirtymät, joissa toisen sivuston sivu
/// vie lähiverkon palvelimelle, myös paluun kirjautumispalvelusta (OIDC). Sama osoite sovelluksen omana latauksena
/// toimii, ja kirjautumiseväste kulkee mukana. Siksi tällainen siirtymä perutaan ja tehdään uudelleen sovelluksesta.
/// Uudelleenlataus päästetään läpi kerran (`ohita`), joten silmukkaa ei synny.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn uudelleen_sovelluksesta(u: &Url, palvelin: &Url, nykyinen: &Mutex<Option<Url>>, ohita: &Mutex<Option<String>>) -> bool {
    if !sama_palvelin(u, palvelin) {
        return false;
    }
    let mut o = ohita.lock().unwrap_or_else(|e| e.into_inner());
    if o.as_deref() == Some(u.as_str()) {
        *o = None;
        return false;
    }
    let toiselta = nykyinen
        .lock()
        .ok()
        .and_then(|n| n.clone())
        .is_some_and(|n| matches!(n.scheme(), "http" | "https") && !sama_palvelin(&n, palvelin));
    if toiselta {
        *o = Some(u.as_str().to_string());
    }
    toiselta
}

fn tunnistekoodi(palvelin: &Url, mpv: bool, upotus: bool) -> String {
    let alkupera = serde_json::to_string(&alkuperä(palvelin)).unwrap_or_else(|_| "\"\"".into());
    // 0.40.0: `jarjestelma` = soitinpaneeli, näytön esto, ilmoitukset ja ilmoitusalue (Linux).
    let jarjestelma = cfg!(target_os = "linux");
    // 0.40.0: Flatpak päivittyy Flatpakin kautta (sivu näyttää ohjeen napin sijaan).
    let flatpak = paivitys::flatpak();
    let paivitys = !flatpak;
    // 0.40.0: Linuxilla ei valikkoriviä: koko näyttö (F11) ja uudelleenlataus (F5, Ctrl+R) näppäimistä.
    let valikko = !cfg!(target_os = "linux");
    let nappaimet = if valikko {
        ""
    } else {
        "addEventListener('keydown',function(e){if(e.defaultPrevented)return;if(e.key==='F11'){e.preventDefault();var i=window.__TAURI_INTERNALS__;i&&i.invoke('sovellus_toiminto',{toiminto:'koko'});}else if(e.key==='F5'||((e.ctrlKey||e.metaKey)&&!e.shiftKey&&!e.altKey&&(e.key==='r'||e.key==='R'))){e.preventDefault();location.reload();}},true);"
    };
    format!(
        "(function(){{if(location.origin!=={alkupera})return;Object.defineProperty(window,'deplexTyopoyta',{{value:Object.freeze({{versio:{versio},mpv:{mpv},upotus:{upotus},lataukset:true,paivitys:{paivitys},jarjestelma:{jarjestelma},flatpak:{flatpak},valikko:{valikko}}}),writable:false,configurable:false}});{nappaimet}}})();",
        versio = serde_json::to_string(&oma_versio()).unwrap_or_default(),
    )
}

/// Sovelluskuoren oma kieli (valikot, ilmoitusalue, ilmoitukset): käyttöjärjestelmän asetuksista.
fn kieli() -> &'static str {
    let k = sys_locale::get_locale().or_else(|| std::env::var("LANG").ok()).unwrap_or_default().to_lowercase();
    if k.starts_with("se") {
        "se"
    } else if k.starts_with("fi") {
        "fi"
    } else {
        "en"
    }
}

/// 0.40.0: ilmoitusalueen kuvake (Linux, jos alueen kirjasto löytyy): Näytä Deplex · Lataukset · Lopeta.
#[cfg(target_os = "linux")]
fn ilmoitusalue(app: &AppHandle) -> tauri::Result<bool> {
    use tauri::tray::TrayIconBuilder;
    if std::env::var_os("DEPLEX_EI_JARJESTELMAA").is_some() || !jarjestelma::ilmoitusalueen_kirjasto() {
        return Ok(false);
    }
    let (nayta, lataukset, lopeta) = match kieli() {
        "se" => ("Čájet Deplexa", "Viežžamat", "Heaittit"),
        "fi" => ("Näytä Deplex", "Lataukset", "Lopeta"),
        _ => ("Show Deplex", "Downloads", "Quit"),
    };
    let valikko = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "alue-nayta", nayta, true, None::<&str>)?,
            &MenuItem::with_id(app, "lataukset", lataukset, true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "alue-lopeta", lopeta, true, None::<&str>)?,
        ],
    )?;
    let mut b = TrayIconBuilder::with_id("deplex").tooltip("Deplex").menu(&valikko);
    if let Some(k) = app.default_window_icon() {
        b = b.icon(k.clone());
    }
    b.build(app)?;
    Ok(true)
}

/// 0.40.0: suljetaanko ikkuna ilmoitusalueelle (latauksia kesken tai käyttäjän valinta, ja alue näkyy).
#[cfg(target_os = "linux")]
fn sulje_taustalle(app: &AppHandle) -> bool {
    let Some(tila) = app.try_state::<Sovellus>() else { return false };
    if !tila.ilmoitusalue.load(std::sync::atomic::Ordering::Relaxed) || !jarjestelma::ilmoitusalue_nakyy() {
        return false;
    }
    lue_asetukset(app).taustalle == Some(true) || tila.lataukset.kesken()
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn valikko(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    // Macin ja Windowsin ohjelmilla ei ole LANG-muuttujaa: kieli käyttöjärjestelmän asetuksista.
    let kieli = sys_locale::get_locale().or_else(|| std::env::var("LANG").ok()).unwrap_or_default().to_lowercase();
    let fi = kieli.starts_with("fi");
    // Pohjoissaame: luonnoskäännökset 12.12.2026 (sanasto tarkistettu).
    let se = kieli.starts_with("se");
    let koko_nappi = if cfg!(target_os = "macos") { "Ctrl+Cmd+F" } else { "F11" };
    let (vaihda, lataa, koko, tv, lataukset) = if se {
        ("Molsso bálvá", "Ládde ođđasit", "Ollesšearbma", "Sajáiduhte TV:i…", "Viežžamat")
    } else if fi {
        ("Vaihda palvelin", "Lataa uudelleen", "Koko näyttö", "Asenna televisioon…", "Lataukset")
    } else {
        ("Change server", "Reload", "Full screen", "Install on a TV…", "Downloads")
    };
    let deplex = Submenu::with_items(
        app,
        "Deplex",
        true,
        &[
            &MenuItem::with_id(app, "vaihda", vaihda, true, None::<&str>)?,
            &MenuItem::with_id(app, "lataa", lataa, true, Some("CmdOrCtrl+R"))?,
            &MenuItem::with_id(app, "koko", koko, true, Some(koko_nappi))?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "lataukset", lataukset, true, None::<&str>)?,
            &MenuItem::with_id(app, "tv", tv, true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    let muokkaa = Submenu::with_items(
        app,
        if se { "Rievdat" } else if fi { "Muokkaa" } else { "Edit" },
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    Menu::with_items(app, &[&deplex, &muokkaa])
}

fn main() {
    // 0.40.0: ohjelman nimi ennen GTK:ta. Wayland tunnistaa ikkunan tällä nimellä (app_id) ja hakee kuvakkeen samannimisestä
    // .desktop-tiedostosta: .deb/AppImage "Deplex" (Deplex.desktop, StartupWMClass=Deplex), Flatpak sovelluksen tunniste.
    // Ennen nimi oli ohjelmatiedoston "deplex-desktop", jolle ei ole .desktop-tiedostoa: Waylandissa oletuskuvake.
    #[cfg(target_os = "linux")]
    glib::set_prgname(Some(std::env::var("FLATPAK_ID").ok().filter(|s| !s.is_empty()).as_deref().unwrap_or("Deplex")));
    // 0.40.0: Deplex on jo auki (ehkä ilmoitusalueella): näytetään se, ei toista ikkunaa.
    #[cfg(target_os = "linux")]
    if jarjestelma::toinen_kaynnistys() {
        return;
    }
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            palvelin_hae,
            palvelin_aseta,
            mpv_toista,
            mpv_tila,
            mpv_lopeta,
            tv_asenna,
            tv_tila,
            tv_versio,
            lataus_lisaa,
            lataukset_lista,
            lataus_pysayta,
            lataus_poista,
            lataus_kohta,
            lataus_synkronoitu,
            lataus_toista,
            lataukset_avaa,
            palvelin_avaa,
            paivitys_asenna,
            paivitys_tila,
            upotus_toista,
            upotus_tila,
            upotus_ohjaa,
            upotus_lopeta,
            ikkuna_koko,
            media_seuraava,
            nayton_esto,
            ilmoita,
            tyopoyta_asetukset,
            tyopoyta_asetukset_aseta,
            sovellus_toiminto
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let asetukset = lue_asetukset(&handle);
            let palvelin = asetukset.palvelin.as_deref().and_then(|s| normalisoi(s).ok());
            let mpv = mpv::Mpv::uusi(app.path().resource_dir().ok().as_deref());
            let mpv_on = mpv.saatavilla();
            let kansio = app.path().app_data_dir().map(|d| d.join("lataukset")).unwrap_or_else(|_| std::env::temp_dir().join("deplex-lataukset"));
            let lataukset = lataukset::Lataukset::uusi(kansio);
            // 0.34.0: sisäinen toisto vain, kun palvelin on valittu (aloitussivulla ei toisteta mitään).
            #[cfg(target_os = "linux")]
            let upotus = if palvelin.is_some() { upotus::Upotus::uusi() } else { None };
            app.manage(Sovellus {
                palvelin: Mutex::new(palvelin.clone()),
                mpv: Mutex::new(mpv),
                tv: tv::Tila::default(),
                lataukset,
                paivitys: Mutex::new(String::new()),
                #[cfg(target_os = "linux")]
                upotus: upotus.clone(),
                ilmoitusalue: Default::default(),
                ilmoitusajat: Default::default(),
            });
            let upotus_on = app.state::<Sovellus>().upotus_saatavilla();
            // 0.40.0: soitinpaneeli, näytön esto, ilmoitukset ja ilmoitusalue (Linux).
            #[cfg(target_os = "linux")]
            {
                jarjestelma::kaynnista(&handle, upotus.clone());
                match ilmoitusalue(&handle) {
                    Ok(on) => app.state::<Sovellus>().ilmoitusalue.store(on, std::sync::atomic::Ordering::Relaxed),
                    Err(e) => eprintln!("ilmoitusalue: {e}"),
                }
            }
            {
                let a = handle.clone();
                app.state::<Sovellus>().lataukset.aseta_ilmoittaja(Box::new(move |l| {
                    if lue_asetukset(&a).ilmoitukset == Some(false) {
                        return;
                    }
                    let valmis = l.tila == "valmis";
                    let otsikko = match (kieli(), valmis) {
                        ("se", true) => "Viežžan lea gárvvis",
                        ("se", false) => "Viežžan ii lihkostuvvan",
                        ("fi", true) => "Lataus valmis",
                        ("fi", false) => "Lataus epäonnistui",
                        (_, true) => "Download complete",
                        (_, false) => "Download failed",
                    };
                    let nimi = match &l.sarja {
                        Some(s) if !s.is_empty() => format!("{s}: {}", l.nimi),
                        _ => l.nimi.clone(),
                    };
                    ilmoita_tyopoydalle(&a, otsikko.to_string(), nimi);
                }));
            }

            let url = match &palvelin {
                Some(p) => {
                    // Palvelimen sivulle vain mpv-komennot, vain sen omalle osoitteelle.
                    app.add_capability(
                        CapabilityBuilder::new("palvelin")
                            .remote(format!("{}/*", alkuperä(p)))
                            // 0.29.0: vain palvelimen sivulle; Taurin oletus koskisi myös sovelluksen omia sivuja.
                            .local(false)
                            .window("main")
                            .permission("allow-mpv-toista")
                            .permission("allow-mpv-tila")
                            .permission("allow-mpv-lopeta")
                            .permission("allow-lataus-lisaa")
                            .permission("allow-lataukset-lista")
                            .permission("allow-lataus-pysayta")
                            .permission("allow-lataus-poista")
                            .permission("allow-lataus-kohta")
                            .permission("allow-lataus-synkronoitu")
                            .permission("allow-lataus-toista")
                            .permission("allow-lataukset-avaa")
                            .permission("allow-paivitys-asenna")
                            .permission("allow-paivitys-tila")
                            .permission("allow-upotus-toista")
                            .permission("allow-upotus-tila")
                            .permission("allow-upotus-ohjaa")
                            .permission("allow-upotus-lopeta")
                            .permission("allow-ikkuna-koko")
                            .permission("allow-media-seuraava")
                            .permission("allow-nayton-esto")
                            .permission("allow-ilmoita")
                            .permission("allow-tyopoyta-asetukset")
                            .permission("allow-tyopoyta-asetukset-aseta")
                            .permission("allow-sovellus-toiminto"),
                    )?;
                    WebviewUrl::External(p.clone())
                }
                None => WebviewUrl::App("index.html".into()),
            };
            let mut ikkuna = WebviewWindowBuilder::new(app, "main", url)
                .title("Deplex")
                .inner_size(1280.0, 800.0)
                .min_inner_size(720.0, 480.0);
            // 0.40.0: valikkorivi vain Macilla ja Windowsilla (Macilla leikepöydän pikanäppäimet tarvitsevat sen).
            #[cfg(not(target_os = "linux"))]
            {
                ikkuna = ikkuna.menu(valikko(&handle)?);
            }
            if let Some(p) = &palvelin {
                ikkuna = ikkuna.initialization_script(tunnistekoodi(p, mpv_on, upotus_on));
            }
            #[cfg(target_os = "macos")]
            if let Some(p) = palvelin.clone() {
                let nykyinen: Arc<Mutex<Option<Url>>> = Default::default();
                let ohita: Mutex<Option<String>> = Default::default();
                let (nykyinen2, kahva) = (nykyinen.clone(), handle.clone());
                ikkuna = ikkuna
                    .on_navigation(move |u| {
                        if !uudelleen_sovelluksesta(u, &p, &nykyinen2, &ohita) {
                            return true;
                        }
                        let (k, kohde) = (kahva.clone(), u.clone());
                        std::thread::spawn(move || {
                            if let Some(w) = k.get_webview_window("main") {
                                let _ = w.navigate(kohde);
                            }
                        });
                        false
                    })
                    .on_page_load(move |_w, ev| {
                        if let Ok(mut n) = nykyinen.lock() {
                            *n = Some(ev.url().clone());
                        }
                    });
            }
            let _ikkuna = ikkuna.build()?;
            #[cfg(target_os = "linux")]
            webkit_linux::aseta_vieritys(&_ikkuna);
            #[cfg(target_os = "linux")]
            if let Some(u) = upotus {
                if let Err(e) = upotus::asenna(&_ikkuna, u) {
                    eprintln!("upotus: {e}");
                }
            }
            if let Some(p) = &palvelin {
                tarkista_yhteys(handle.clone(), p.clone());
            }
            // Testi (vain debug-käännös): TV-asennusikkuna auki heti, jotta WebDriver pääsee siihen.
            if cfg!(debug_assertions) && std::env::var_os("DEPLEX_TESTI_TV").is_some() {
                avaa_tv_ikkuna(&handle);
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            #[cfg(target_os = "linux")]
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                if w.label() == "main" && sulje_taustalle(w.app_handle()) {
                    api.prevent_close();
                    let _ = w.hide();
                    let (o, t) = match kieli() {
                        "se" => ("Deplex lea ain rabas", "Deplex lea dieđihanguovllus. Lataukset ja viežžamat jotkojuvvojit."),
                        "fi" => ("Deplex on yhä auki", "Deplex on ilmoitusalueella, ja lataukset jatkuvat."),
                        _ => ("Deplex is still open", "Deplex is in the system tray, and downloads continue."),
                    };
                    if lue_asetukset(w.app_handle()).ilmoitukset != Some(false) {
                        jarjestelma::ilmoita(o, t);
                    }
                }
            }
            #[cfg(not(target_os = "linux"))]
            let _ = (w, e);
        })
        .on_menu_event(|app, event| {
            #[cfg(target_os = "linux")]
            match event.id().as_ref() {
                "alue-nayta" => {
                    jarjestelma::nayta_ikkuna(app);
                    return;
                }
                "alue-lopeta" => {
                    app.exit(0);
                    return;
                }
                _ => {}
            }
            suorita_toiminto(app, event.id().as_ref());
        })
        .build(tauri::generate_context!())
        .expect("Deplex-sovellus ei käynnistynyt")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(tila) = app.try_state::<Sovellus>() {
                    if let Ok(mut m) = tila.mpv.lock() {
                        m.lopeta();
                    }
                    #[cfg(target_os = "linux")]
                    if let Some(u) = &tila.upotus {
                        u.lopeta();
                    }
                }
                #[cfg(target_os = "linux")]
                webkit_linux::lopeta_web_prosessit();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osoitteen_normalisointi() {
        assert_eq!(normalisoi("media.example.org").unwrap().as_str(), "https://media.example.org/");
        assert_eq!(normalisoi("http://192.168.1.5:8080").unwrap().as_str(), "http://192.168.1.5:8080/");
        assert_eq!(normalisoi("https://x.org/deplex?a=1#b").unwrap().as_str(), "https://x.org/deplex/");
        assert!(normalisoi("file:///etc/passwd").is_err());
        assert!(normalisoi("javascript:alert(1)").is_err());
        assert!(normalisoi("https://user:pw@x.org").is_err());
    }

    /// 0.42.3: Macin siirtymäkorjaus: toiselta sivustolta palvelimelle ladataan uudelleen, ja vain kerran.
    #[test]
    fn siirtyma_toiselta_sivustolta_uudelleen_kerran() {
        let u = |s: &str| Url::parse(s).unwrap();
        let p = u("https://media.example.org/");
        let paluu = u("https://media.example.org/auth/callback?code=a&state=b");
        let kirjautuminen = Mutex::new(Some(u("https://login.example.com/flow/x/")));
        let ohita = Mutex::new(None);
        assert!(uudelleen_sovelluksesta(&paluu, &p, &kirjautuminen, &ohita), "kirjautumispalvelusta: perutaan ja ladataan uudelleen");
        assert!(!uudelleen_sovelluksesta(&paluu, &p, &kirjautuminen, &ohita), "sovelluksen oma uudelleenlataus päästetään läpi");
        assert!(uudelleen_sovelluksesta(&paluu, &p, &kirjautuminen, &ohita), "uusi siirtymä taas uudelleen");
        let ulos = u("https://login.example.com/authorize");
        assert!(!uudelleen_sovelluksesta(&ulos, &p, &kirjautuminen, &Mutex::new(None)), "muut kohteet ennallaan");
        for ennallaan in [Some(u("https://media.example.org/")), None, Some(u("about:blank")), Some(u("tauri://localhost/index.html"))] {
            let nykyinen = Mutex::new(ennallaan.clone());
            assert!(!uudelleen_sovelluksesta(&paluu, &p, &nykyinen, &Mutex::new(None)), "{ennallaan:?}");
        }
    }

    #[test]
    fn tunniste_vain_palvelimelle() {
        let k = tunnistekoodi(&Url::parse("https://media.example.org/").unwrap(), true, false);
        assert!(k.contains(r#"location.origin!=="https://media.example.org""#));
        assert!(k.contains("mpv:true"));
    }
}
