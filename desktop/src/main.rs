// Deplex-työpöytäsovellus (0.22.0 Linux, 0.24.0 Mac ja Windows). Avaa Deplex-palvelimen oman käyttöliittymän ikkunaan ja toistaa videot
// mpv:llä. Palvelimen sivu saa vain mpv-komennot (ajon aikana lisätty lupa, vain palvelimen osoitteelle), ja
// komennot hyväksyvät vain saman palvelimen osoitteet. Salasanoja tai evästeitä sovellus ei käsittele: kirjautuminen
// on palvelimen oma, ja istunto säilyy WebKitin omassa tallennuksessa.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod mpv;
mod tv;

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::ipc::CapabilityBuilder;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use url::Url;

const VERSIO: &str = env!("CARGO_PKG_VERSION");

#[derive(Default, Serialize, Deserialize)]
struct Asetukset {
    palvelin: Option<String>,
}

struct Sovellus {
    palvelin: Mutex<Option<Url>>,
    mpv: Mutex<mpv::Mpv>,
    tv: tv::Tila,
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
    tallenna_asetukset(&app, &Asetukset { palvelin: Some(palvelin.to_string()) })?;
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

#[tauri::command]
fn mpv_lopeta(tila: State<'_, Sovellus>) -> Result<(), String> {
    tila.mpv.lock().map_err(|_| "lukko")?.lopeta();
    Ok(())
}

/// Palvelimen sivulle lisättävä tunniste (`window.deplexTyopoyta`), vain palvelimen omalla osoitteella.
fn tunnistekoodi(palvelin: &Url, mpv: bool) -> String {
    let alkupera = serde_json::to_string(&alkuperä(palvelin)).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(function(){{if(location.origin!=={alkupera})return;Object.defineProperty(window,'deplexTyopoyta',{{value:Object.freeze({{versio:{versio},mpv:{mpv}}}),writable:false,configurable:false}});}})();",
        versio = serde_json::to_string(VERSIO).unwrap_or_default(),
    )
}

fn valikko(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    // Macin ja Windowsin ohjelmilla ei ole LANG-muuttujaa: kieli käyttöjärjestelmän asetuksista.
    let fi = sys_locale::get_locale().or_else(|| std::env::var("LANG").ok()).unwrap_or_default().to_lowercase().starts_with("fi");
    let koko_nappi = if cfg!(target_os = "macos") { "Ctrl+Cmd+F" } else { "F11" };
    let (vaihda, lataa, koko, tv) = if fi {
        ("Vaihda palvelin", "Lataa uudelleen", "Koko näyttö", "Asenna televisioon…")
    } else {
        ("Change server", "Reload", "Full screen", "Install on a TV…")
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
            &MenuItem::with_id(app, "tv", tv, true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    let muokkaa = Submenu::with_items(
        app,
        if fi { "Muokkaa" } else { "Edit" },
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
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![palvelin_hae, palvelin_aseta, mpv_toista, mpv_tila, mpv_lopeta, tv_asenna, tv_tila, tv_versio])
        .setup(|app| {
            let handle = app.handle().clone();
            let asetukset = lue_asetukset(&handle);
            let palvelin = asetukset.palvelin.as_deref().and_then(|s| normalisoi(s).ok());
            let mpv = mpv::Mpv::uusi(app.path().resource_dir().ok().as_deref());
            let mpv_on = mpv.saatavilla();
            app.manage(Sovellus { palvelin: Mutex::new(palvelin.clone()), mpv: Mutex::new(mpv), tv: tv::Tila::default() });

            let url = match &palvelin {
                Some(p) => {
                    // Palvelimen sivulle vain mpv-komennot, vain sen omalle osoitteelle.
                    app.add_capability(
                        CapabilityBuilder::new("palvelin")
                            .remote(format!("{}/*", alkuperä(p)))
                            .window("main")
                            .permission("allow-mpv-toista")
                            .permission("allow-mpv-tila")
                            .permission("allow-mpv-lopeta"),
                    )?;
                    WebviewUrl::External(p.clone())
                }
                None => WebviewUrl::App("index.html".into()),
            };
            let mut ikkuna = WebviewWindowBuilder::new(app, "main", url)
                .title("Deplex")
                .inner_size(1280.0, 800.0)
                .min_inner_size(720.0, 480.0)
                .menu(valikko(&handle)?);
            if let Some(p) = &palvelin {
                ikkuna = ikkuna.initialization_script(tunnistekoodi(p, mpv_on));
            }
            ikkuna.build()?;
            // Testi (vain debug-käännös): TV-asennusikkuna auki heti, jotta WebDriver pääsee siihen.
            if cfg!(debug_assertions) && std::env::var_os("DEPLEX_TESTI_TV").is_some() {
                avaa_tv_ikkuna(&handle);
            }
            Ok(())
        })
        .on_menu_event(|app, event| {
            if event.id().as_ref() == "tv" {
                avaa_tv_ikkuna(app);
                return;
            }
            let Some(w) = app.get_webview_window("main") else { return };
            match event.id().as_ref() {
                "vaihda" => {
                    // Sovelluksen omat sivut: WebView2 (Windows) käyttää http://tauri.localhost, muut tauri://localhost.
                    let aloitus = if cfg!(windows) { "http://tauri.localhost/index.html" } else { "tauri://localhost/index.html" };
                    if let Ok(u) = Url::parse(aloitus) {
                        let _ = w.navigate(u);
                    }
                }
                "lataa" => {
                    let _ = w.eval("location.reload()");
                }
                "koko" => {
                    let koko = w.is_fullscreen().unwrap_or(false);
                    let _ = w.set_fullscreen(!koko);
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("Deplex-sovellus ei käynnistynyt")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(tila) = app.try_state::<Sovellus>() {
                    if let Ok(mut m) = tila.mpv.lock() {
                        m.lopeta();
                    }
                }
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

    #[test]
    fn tunniste_vain_palvelimelle() {
        let k = tunnistekoodi(&Url::parse("https://media.example.org/").unwrap(), true);
        assert!(k.contains(r#"location.origin!=="https://media.example.org""#));
        assert!(k.contains("mpv:true"));
    }
}
