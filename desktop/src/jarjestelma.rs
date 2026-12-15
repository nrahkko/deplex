//! 0.40.0 (Linux): työpöydän palvelut D-Busin kautta. Käytössä GLibin oma D-Bus (gio), joten uusia riippuvuuksia ei
//! tarvita, ja kaikki tapahtuu GTK:n pääsäikeessä.
//!
//! - **Soitinpaneeli ja mediapainikkeet (MPRIS):** kun mpv toistaa sovelluksen ikkunassa, sovellus julkaisee
//!   `org.mpris.MediaPlayer2.deplex.instance<pid>`-nimen: nimi, sarja, kansikuva, kohta, toisto/tauko, kelaus,
//!   seuraava jakso. Selaimen soittimelle ja musiikille WebKit tekee saman itse, joten nimi on olemassa vain
//!   ikkunatoiston ajan (ei kahta soitinta paneelissa).
//! - **Näyttö pysyy päällä:** näytönsäästäjä ja virransäästö estetään, kun video toistuu (ikkunatoisto itse, selaimen
//!   soitin sivun pyynnöstä). Ensin `org.freedesktop.ScreenSaver` (KDE, Xfce ym.), sitten GNOMEn istunnonhallinta.
//! - **Ilmoitukset:** `org.freedesktop.Notifications` (kaikki työpöydät).
//! - **Yksi ikkuna:** toinen käynnistys näyttää jo auki olevan ikkunan (myös ilmoitusalueelle piilotetun).
//! - **Ilmoitusalue:** onko alueella näyttäjä (`org.kde.StatusNotifierWatcher`). GNOME ilman laajennusta ei näytä
//!   kuvaketta, joten ikkunaa ei silloin koskaan piiloteta sinne.
//!
//! Ilman istuntoväylää (esim. testit ilman D-Busia) kaikki tämä on pois päältä, eikä mikään kaadu.
//! `DEPLEX_EI_JARJESTELMAA=1` kytkee sen pois.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use gio::prelude::*;
use glib::variant::ObjectPath;
use glib::{Variant, VariantDict};
use tauri::{AppHandle, Manager};

use crate::upotus::{Komento, Upotus};

const SOVELLUS: &str = "io.github.nrahkko.deplex.desktop";
const SOVELLUS_POLKU: &str = "/io/github/nrahkko/deplex/desktop";
const MPRIS_POLKU: &str = "/org/mpris/MediaPlayer2";
const RAITA: &str = "/io/github/nrahkko/deplex/raita";
/// Näyttönimi. Työpöydän .desktop-tiedosto ja kuvake: .deb/AppImage (Tauri: productName, mainBinaryName) tai
/// Flatpak (sovelluksen tunniste).
const DESKTOP: &str = "Deplex";

fn tyopoytatiedosto() -> String {
    std::env::var("FLATPAK_ID").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| DESKTOP.to_string())
}

fn kuvake() -> String {
    std::env::var("FLATPAK_ID").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "deplex-desktop".to_string())
}

const MPRIS_XML: &str = r#"<node>
 <interface name="org.mpris.MediaPlayer2">
  <method name="Raise"/>
  <method name="Quit"/>
  <property name="CanQuit" type="b" access="read"/>
  <property name="CanRaise" type="b" access="read"/>
  <property name="HasTrackList" type="b" access="read"/>
  <property name="Identity" type="s" access="read"/>
  <property name="DesktopEntry" type="s" access="read"/>
  <property name="SupportedUriSchemes" type="as" access="read"/>
  <property name="SupportedMimeTypes" type="as" access="read"/>
 </interface>
 <interface name="org.mpris.MediaPlayer2.Player">
  <method name="Next"/>
  <method name="Previous"/>
  <method name="Pause"/>
  <method name="PlayPause"/>
  <method name="Stop"/>
  <method name="Play"/>
  <method name="Seek"><arg direction="in" name="Offset" type="x"/></method>
  <method name="SetPosition"><arg direction="in" name="TrackId" type="o"/><arg direction="in" name="Position" type="x"/></method>
  <method name="OpenUri"><arg direction="in" name="Uri" type="s"/></method>
  <signal name="Seeked"><arg name="Position" type="x"/></signal>
  <property name="PlaybackStatus" type="s" access="read"/>
  <property name="Rate" type="d" access="readwrite"/>
  <property name="Metadata" type="a{sv}" access="read"/>
  <property name="Volume" type="d" access="readwrite"/>
  <property name="Position" type="x" access="read"/>
  <property name="MinimumRate" type="d" access="read"/>
  <property name="MaximumRate" type="d" access="read"/>
  <property name="CanGoNext" type="b" access="read"/>
  <property name="CanGoPrevious" type="b" access="read"/>
  <property name="CanPlay" type="b" access="read"/>
  <property name="CanPause" type="b" access="read"/>
  <property name="CanSeek" type="b" access="read"/>
  <property name="CanControl" type="b" access="read"/>
 </interface>
</node>"#;

const SOVELLUS_XML: &str = r#"<node><interface name="io.github.nrahkko.deplex.desktop"><method name="Nayta"/></interface></node>"#;

/// Soitinpaneelin tiedot nykyisestä toistosta (sivulta `upotus_toista`-komennolla; mikä tahansa säie).
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Tiedot {
    pub otsikko: String,
    pub alaotsikko: String,
    pub kuva: Option<String>,
    pub seuraava: bool,
}

fn tiedot() -> &'static Mutex<Tiedot> {
    static T: OnceLock<Mutex<Tiedot>> = OnceLock::new();
    T.get_or_init(Default::default)
}

/// Asettaa uuden toiston tiedot. Kuva hyväksytään vain saman palvelimen http(s)-osoitteena.
pub fn aseta_tiedot(t: &crate::mpv::Toisto, palvelin: &url::Url) {
    let kuva = t.kuva().and_then(|k| crate::mpv::sallittu(k, palvelin).ok());
    let siisti = |s: &str| crate::mpv::siisti_otsikko(s).chars().take(200).collect::<String>();
    if let Ok(mut x) = tiedot().lock() {
        *x = Tiedot { otsikko: siisti(t.otsikko()), alaotsikko: t.alaotsikko().map(siisti).unwrap_or_default(), kuva, seuraava: t.seuraava() };
    }
}

pub fn aseta_seuraava(voi: bool) {
    if let Ok(mut x) = tiedot().lock() {
        x.seuraava = voi;
    }
}

/// Paneelin näkemä tila: vertailuun (muuttuiko jotain, josta pitää kertoa).
#[derive(Clone, Default, PartialEq, Debug)]
struct Nakyma {
    toistaa: bool,
    tauko: bool,
    kesto_us: i64,
    voimakkuus: f64,
    tiedot: Tiedot,
}

#[derive(Default)]
struct Tila {
    yhteys: Option<gio::DBusConnection>,
    /// MPRIS-olion rekisteröinnit ja väylänimi (vain ikkunatoiston ajan).
    mpris: Option<(Vec<gio::RegistrationId>, gio::OwnerId)>,
    edellinen: Nakyma,
    edellinen_kohta: f64,
    /// Näytönsäästäjän esto: (tapa, eväste). Tapa 0 = freedesktop, 1 = GNOME.
    esto: Option<(u8, u32)>,
    esto_pyydetty: bool,
    /// Sivu pyysi estoa (selaimen soitin toistaa).
    sivun_esto: bool,
}

thread_local! {
    static TILA: RefCell<Tila> = RefCell::new(Tila::default());
}

fn kaytossa() -> bool {
    std::env::var_os("DEPLEX_EI_JARJESTELMAA").is_none()
}

/// Istuntoväylä, tai `None` (ei väylää: kaikki tämä pois päältä).
fn yhteys() -> Option<gio::DBusConnection> {
    TILA.with(|t| t.borrow().yhteys.clone())
}

/// Ennen Taurin käynnistystä (pääsäie): jos Deplex on jo auki, näytetään sen ikkuna ja palautetaan `true`
/// (tämä käynnistys lopetetaan). Muuten varataan sovelluksen nimi väylältä.
pub fn toinen_kaynnistys() -> bool {
    if !kaytossa() {
        return false;
    }
    glib::set_application_name(DESKTOP);
    let Ok(c) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else { return false };
    TILA.with(|t| t.borrow_mut().yhteys = Some(c.clone()));
    // RequestName(nimi, DO_NOT_QUEUE = 4) → 1 = saatiin, 3 = jollakin muulla.
    let vastaus = c.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "RequestName",
        Some(&(SOVELLUS, 4u32).to_variant()),
        Some(glib::VariantTy::new("(u)").unwrap()),
        gio::DBusCallFlags::NONE,
        2000,
        gio::Cancellable::NONE,
    );
    match vastaus.ok().and_then(|v| v.get::<(u32,)>()) {
        Some((3,)) => {
            let _ = c.call_sync(Some(SOVELLUS), SOVELLUS_POLKU, SOVELLUS, "Nayta", None, None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE);
            true
        }
        _ => false,
    }
}

/// Taurin setupissa (pääsäie): sovelluksen oma olio (toisen käynnistyksen "Näytä") ja ikkunatoiston seuranta.
pub fn kaynnista(app: &AppHandle, upotus: Option<Arc<Upotus>>) {
    let Some(c) = yhteys() else { return };
    if let Some(info) = gio::DBusNodeInfo::for_xml(SOVELLUS_XML).ok().and_then(|n| n.lookup_interface(SOVELLUS)) {
        let a = app.clone();
        let _ = c
            .register_object(SOVELLUS_POLKU, &info)
            .method_call(move |_, _, _, _, _, _, kutsu| {
                nayta_ikkuna(&a);
                kutsu.return_value(None);
            })
            .build();
    }
    let a = app.clone();
    glib::timeout_add_local(Duration::from_millis(1000), move || {
        paivita(&a, upotus.as_deref());
        glib::ControlFlow::Continue
    });
}

pub fn nayta_ikkuna(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Kerran sekunnissa: soitinpaneeli ja näytön esto ikkunatoiston mukaan.
fn paivita(app: &AppHandle, upotus: Option<&Upotus>) {
    let (toistaa, tauko, kohta, kesto, voimakkuus) = upotus.map(|u| u.paneelin_tila()).unwrap_or((false, false, 0.0, 0.0, 1.0));
    let nakyma = Nakyma {
        toistaa,
        tauko,
        kesto_us: (kesto.max(0.0) * 1e6) as i64,
        voimakkuus,
        tiedot: tiedot().lock().map(|t| t.clone()).unwrap_or_default(),
    };
    if toistaa {
        if TILA.with(|t| t.borrow().mpris.is_none()) && upotus.is_some() {
            julkaise(app);
        }
        let (muuttui, hyppy) = TILA.with(|t| {
            let mut t = t.borrow_mut();
            let muuttui = t.edellinen != nakyma;
            // Kohta liikkuu tasaisesti toistossa; selvä poikkeama = kelaus muualta (sivun ohjaimet).
            let odotettu = if t.edellinen.tauko || !t.edellinen.toistaa { t.edellinen_kohta } else { t.edellinen_kohta + 1.0 };
            let hyppy = t.edellinen.toistaa && (kohta - odotettu).abs() > 2.5;
            t.edellinen = nakyma.clone();
            t.edellinen_kohta = kohta;
            (muuttui, hyppy)
        });
        if muuttui {
            kerro_muutokset(&nakyma);
        }
        if hyppy {
            kerro_kelaus(kohta);
        }
    } else if TILA.with(|t| t.borrow().mpris.is_some()) {
        poista_julkaisu();
        TILA.with(|t| {
            let mut t = t.borrow_mut();
            t.edellinen = Nakyma::default();
            t.edellinen_kohta = 0.0;
        });
    }
    let esto = (toistaa && !tauko) || TILA.with(|t| t.borrow().sivun_esto);
    aseta_esto(esto);
}

fn metadata(n: &Nakyma) -> Variant {
    let d = VariantDict::new(None);
    d.insert_value("mpris:trackid", &ObjectPath::try_from(RAITA).unwrap().to_variant());
    if n.kesto_us > 0 {
        d.insert_value("mpris:length", &n.kesto_us.to_variant());
    }
    d.insert_value("xesam:title", &n.tiedot.otsikko.to_variant());
    if !n.tiedot.alaotsikko.is_empty() {
        d.insert_value("xesam:artist", &vec![n.tiedot.alaotsikko.clone()].to_variant());
        d.insert_value("xesam:album", &n.tiedot.alaotsikko.to_variant());
    }
    if let Some(k) = &n.tiedot.kuva {
        d.insert_value("mpris:artUrl", &k.to_variant());
    }
    d.end()
}

fn tila_teksti(n: &Nakyma) -> &'static str {
    match (n.toistaa, n.tauko) {
        (false, _) => "Stopped",
        (true, true) => "Paused",
        (true, false) => "Playing",
    }
}

fn julkaise(app: &AppHandle) {
    let Some(c) = yhteys() else { return };
    let Ok(solmu) = gio::DBusNodeInfo::for_xml(MPRIS_XML) else { return };
    let mut idt = Vec::new();
    for nimi in ["org.mpris.MediaPlayer2", "org.mpris.MediaPlayer2.Player"] {
        let Some(info) = solmu.lookup_interface(nimi) else { continue };
        let a = app.clone();
        let a2 = app.clone();
        let a3 = app.clone();
        let r = c
            .register_object(MPRIS_POLKU, &info)
            .method_call(move |_, _, _, rajapinta, metodi, param, kutsu| {
                if let Some(u) = upotus_tilasta(&a) {
                    metodikutsu(&a, &u, rajapinta.unwrap_or(""), metodi, &param);
                }
                kutsu.return_value(None);
            })
            .property(move |_, _, _, _rajapinta, ominaisuus| ominaisuus_arvo(&a2, ominaisuus))
            .set_property(move |_, _, _, _, ominaisuus, arvo| {
                if ominaisuus == "Volume" {
                    if let (Some(v), Some(u)) = (arvo.get::<f64>(), upotus_tilasta(&a3)) {
                        let _ = u.ohjaa(Komento::Voimakkuus(v * 100.0));
                    }
                }
                true
            })
            .build();
        if let Ok(id) = r {
            idt.push(id);
        }
    }
    let nimi = format!("org.mpris.MediaPlayer2.deplex.instance{}", std::process::id());
    let omistus = gio::bus_own_name_on_connection(&c, &nimi, gio::BusNameOwnerFlags::NONE, |_, _| {}, |_, _| {});
    TILA.with(|t| t.borrow_mut().mpris = Some((idt, omistus)));
}

fn upotus_tilasta(app: &AppHandle) -> Option<Arc<Upotus>> {
    app.try_state::<crate::Sovellus>().and_then(|s| s.upotus.clone())
}

fn poista_julkaisu() {
    let Some(c) = yhteys() else { return };
    if let Some((idt, omistus)) = TILA.with(|t| t.borrow_mut().mpris.take()) {
        gio::bus_unown_name(omistus);
        for id in idt {
            let _ = c.unregister_object(id);
        }
    }
}

fn ominaisuus_arvo(app: &AppHandle, nimi: &str) -> Variant {
    let n = TILA.with(|t| t.borrow().edellinen.clone());
    let kohta = TILA.with(|t| t.borrow().edellinen_kohta);
    let paalla = upotus_tilasta(app).map(|u| u.paneelin_tila());
    let (toistaa, kohta_nyt) = paalla.map(|p| (p.0, p.2)).unwrap_or((n.toistaa, kohta));
    match nimi {
        "CanQuit" | "HasTrackList" | "CanGoPrevious" => false.to_variant(),
        "CanRaise" | "CanPlay" | "CanPause" | "CanSeek" | "CanControl" => true.to_variant(),
        "CanGoNext" => n.tiedot.seuraava.to_variant(),
        "Identity" => DESKTOP.to_variant(),
        "DesktopEntry" => tyopoytatiedosto().to_variant(),
        "SupportedUriSchemes" | "SupportedMimeTypes" => Vec::<String>::new().to_variant(),
        "PlaybackStatus" => tila_teksti(&Nakyma { toistaa, ..n }).to_variant(),
        "Rate" | "MinimumRate" | "MaximumRate" => 1.0f64.to_variant(),
        "Metadata" => metadata(&n),
        "Volume" => n.voimakkuus.to_variant(),
        "Position" => ((kohta_nyt.max(0.0) * 1e6) as i64).to_variant(),
        _ => false.to_variant(),
    }
}

fn metodikutsu(app: &AppHandle, u: &Upotus, rajapinta: &str, metodi: &str, param: &Variant) {
    if rajapinta == "org.mpris.MediaPlayer2" {
        if metodi == "Raise" {
            nayta_ikkuna(app);
        }
        return;
    }
    let (_, tauko, kohta, _, _) = u.paneelin_tila();
    match metodi {
        "Play" => {
            let _ = u.ohjaa(Komento::Tauko(false));
        }
        "Pause" => {
            let _ = u.ohjaa(Komento::Tauko(true));
        }
        "PlayPause" => {
            let _ = u.ohjaa(Komento::Tauko(!tauko));
        }
        "Seek" => {
            if let Some((us,)) = param.get::<(i64,)>() {
                let _ = u.ohjaa(Komento::SiirrySuhteellinen(us as f64 / 1e6));
                kerro_kelaus((kohta + us as f64 / 1e6).max(0.0));
            }
        }
        "SetPosition" => {
            if let Some((_, us)) = param.get::<(ObjectPath, i64)>() {
                if us >= 0 {
                    let _ = u.ohjaa(Komento::Siirry(us as f64 / 1e6));
                    kerro_kelaus(us as f64 / 1e6);
                }
            }
        }
        // Seuraava jakso ja lopetus kulkevat sivun kautta, jotta katselukohta raportoidaan oikein.
        "Next" => laheta_sivulle(app, "seuraava"),
        "Stop" => laheta_sivulle(app, "lopeta"),
        _ => {}
    }
}

/// Toiminto toistosivulle (`deplex-media`-tapahtuma). Vain palvelimen omalle sivulle.
fn laheta_sivulle(app: &AppHandle, toiminto: &str) {
    let Some(w) = app.get_webview_window("main") else { return };
    let palvelin = app.try_state::<crate::Sovellus>().and_then(|s| s.palvelin.lock().ok().and_then(|p| p.clone()));
    let (Some(p), Ok(nyt)) = (palvelin, w.url()) else { return };
    if !crate::sama_palvelin(&p, &nyt) {
        return;
    }
    let _ = w.eval(format!(
        "window.dispatchEvent(new CustomEvent('deplex-media',{{detail:{{toiminto:{}}}}}))",
        serde_json::to_string(toiminto).unwrap_or_default()
    ));
}

fn kerro_muutokset(n: &Nakyma) {
    let Some(c) = yhteys() else { return };
    let d = VariantDict::new(None);
    d.insert_value("PlaybackStatus", &tila_teksti(n).to_variant());
    d.insert_value("Metadata", &metadata(n));
    d.insert_value("CanGoNext", &n.tiedot.seuraava.to_variant());
    d.insert_value("Volume", &n.voimakkuus.to_variant());
    let param = Variant::tuple_from_iter(["org.mpris.MediaPlayer2.Player".to_variant(), d.end(), Vec::<String>::new().to_variant()]);
    let _ = c.emit_signal(None, MPRIS_POLKU, "org.freedesktop.DBus.Properties", "PropertiesChanged", Some(&param));
}

fn kerro_kelaus(sekunnit: f64) {
    let Some(c) = yhteys() else { return };
    if TILA.with(|t| t.borrow().mpris.is_none()) {
        return;
    }
    let _ = c.emit_signal(None, MPRIS_POLKU, "org.mpris.MediaPlayer2.Player", "Seeked", Some(&(((sekunnit * 1e6) as i64),).to_variant()));
}

// ------------------------------------------------------------------ näytön esto

/// Sivun pyyntö (selaimen soitin toistaa / lopetti). Kutsutaan pääsäikeessä.
pub fn sivun_esto(paalla: bool) {
    TILA.with(|t| t.borrow_mut().sivun_esto = paalla);
    aseta_esto(paalla || TILA.with(|t| t.borrow().edellinen.toistaa && !t.borrow().edellinen.tauko));
}

fn aseta_esto(paalla: bool) {
    let Some(c) = yhteys() else { return };
    let (on, pyydetty) = TILA.with(|t| (t.borrow().esto, t.borrow().esto_pyydetty));
    if paalla && on.is_none() && !pyydetty {
        TILA.with(|t| t.borrow_mut().esto_pyydetty = true);
        let c2 = c.clone();
        // 1. freedesktop (KDE, Xfce, LXQt, Cinnamon…), 2. GNOME.
        c.call(
            Some("org.freedesktop.ScreenSaver"),
            "/org/freedesktop/ScreenSaver",
            "org.freedesktop.ScreenSaver",
            "Inhibit",
            Some(&(DESKTOP, "Video toistuu").to_variant()),
            Some(glib::VariantTy::new("(u)").unwrap()),
            gio::DBusCallFlags::NONE,
            3000,
            gio::Cancellable::NONE,
            move |r| match r.ok().and_then(|v| v.get::<(u32,)>()) {
                Some((eväste,)) => esto_saatu(0, eväste),
                None => {
                    c2.call(
                        Some("org.gnome.SessionManager"),
                        "/org/gnome/SessionManager",
                        "org.gnome.SessionManager",
                        "Inhibit",
                        // flags 8 = tyhjäkäynti (näytönsäästäjä ja näytön sammutus)
                        Some(&(DESKTOP, 0u32, "Video toistuu", 8u32).to_variant()),
                        Some(glib::VariantTy::new("(u)").unwrap()),
                        gio::DBusCallFlags::NONE,
                        3000,
                        gio::Cancellable::NONE,
                        |r| match r.ok().and_then(|v| v.get::<(u32,)>()) {
                            Some((eväste,)) => esto_saatu(1, eväste),
                            None => TILA.with(|t| t.borrow_mut().esto_pyydetty = false),
                        },
                    );
                }
            },
        );
    } else if !paalla {
        if let Some((tapa, eväste)) = on {
            TILA.with(|t| t.borrow_mut().esto = None);
            vapauta(&c, tapa, eväste);
        }
    }
}

fn esto_saatu(tapa: u8, eväste: u32) {
    let tarvitaan = TILA.with(|t| {
        let t = t.borrow();
        t.sivun_esto || (t.edellinen.toistaa && !t.edellinen.tauko)
    });
    TILA.with(|t| {
        let mut t = t.borrow_mut();
        t.esto_pyydetty = false;
        t.esto = Some((tapa, eväste));
    });
    // Toisto ehti loppua pyynnön aikana: vapautetaan heti.
    if !tarvitaan {
        if let Some(c) = yhteys() {
            TILA.with(|t| t.borrow_mut().esto = None);
            vapauta(&c, tapa, eväste);
        }
    }
}

fn vapauta(c: &gio::DBusConnection, tapa: u8, eväste: u32) {
    let (kohde, polku, rajapinta, metodi) = if tapa == 0 {
        ("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver", "UnInhibit")
    } else {
        ("org.gnome.SessionManager", "/org/gnome/SessionManager", "org.gnome.SessionManager", "Uninhibit")
    };
    c.call(Some(kohde), polku, rajapinta, metodi, Some(&(eväste,).to_variant()), None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE, |_| {});
}

// ------------------------------------------------------------------ ilmoitukset ja ilmoitusalue

/// Työpöytäilmoitus (pääsäie). Tekstit rajataan; tyhjä otsikko ohitetaan.
pub fn ilmoita(otsikko: &str, teksti: &str) {
    let Some(c) = yhteys() else { return };
    let otsikko: String = otsikko.chars().filter(|c| !c.is_control()).take(120).collect();
    if otsikko.trim().is_empty() {
        return;
    }
    // Ilmoitusten runko on palvelimilla osin HTML:ää: merkit pois.
    let teksti: String = teksti.chars().filter(|c| *c == '\n' || !c.is_control()).filter(|c| !matches!(c, '<' | '>' | '&')).take(400).collect();
    let vihjeet = VariantDict::new(None);
    vihjeet.insert_value("desktop-entry", &tyopoytatiedosto().to_variant());
    // Variant tuplen sisällä olisi "v": rakennetaan tuple osista, jotta tyyppi on (susssasa{sv}i).
    let param = Variant::tuple_from_iter([
        DESKTOP.to_variant(),
        0u32.to_variant(),
        kuvake().to_variant(),
        otsikko.to_variant(),
        teksti.to_variant(),
        Vec::<String>::new().to_variant(),
        vihjeet.end(),
        (-1i32).to_variant(),
    ]);
    c.call(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        Some(&param),
        None,
        gio::DBusCallFlags::NONE,
        3000,
        gio::Cancellable::NONE,
        |_| {},
    );
}

/// Onko ilmoitusalueella näyttäjä (KDE, Xfce, Cinnamon, GNOME AppIndicator-laajennuksella).
pub fn ilmoitusalue_nakyy() -> bool {
    let Some(c) = yhteys() else { return false };
    c.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&("org.kde.StatusNotifierWatcher",).to_variant()),
        Some(glib::VariantTy::new("(b)").unwrap()),
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    )
    .ok()
    .and_then(|v| v.get::<(bool,)>())
    .map(|(b,)| b)
    .unwrap_or(false)
}

/// Löytyykö ilmoitusalueen kirjasto (libayatana-appindicator / libappindicator). Ilman sitä Taurin kuvake
/// kaataisi sovelluksen, joten kuvaketta ei silloin luoda.
pub fn ilmoitusalueen_kirjasto() -> bool {
    ["libayatana-appindicator3.so.1", "libappindicator3.so.1", "libayatana-appindicator3.so", "libappindicator3.so"].iter().any(|n| {
        // SAFETY: kirjasto vain avataan ja suljetaan heti; sen alustusfunktiot ovat GTK-kirjaston tavallisia.
        unsafe { libloading::Library::new(*n) }.is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_ja_tila() {
        let n = Nakyma {
            toistaa: true,
            tauko: false,
            kesto_us: 5_000_000,
            voimakkuus: 1.0,
            tiedot: Tiedot { otsikko: "Revontulten yö".into(), alaotsikko: "2024".into(), kuva: Some("https://x.example/kuva.jpg".into()), seuraava: true },
        };
        let m = metadata(&n);
        let d = VariantDict::new(Some(&m));
        assert_eq!(d.lookup::<String>("xesam:title").unwrap(), Some("Revontulten yö".into()));
        assert_eq!(d.lookup::<i64>("mpris:length").unwrap(), Some(5_000_000));
        assert_eq!(d.lookup::<Vec<String>>("xesam:artist").unwrap(), Some(vec!["2024".to_string()]));
        assert_eq!(tila_teksti(&n), "Playing");
        assert_eq!(tila_teksti(&Nakyma { tauko: true, ..n.clone() }), "Paused");
        assert_eq!(tila_teksti(&Nakyma { toistaa: false, ..n }), "Stopped");
    }

    #[test]
    fn rajapintakuvaus_kelpaa() {
        let n = gio::DBusNodeInfo::for_xml(MPRIS_XML).unwrap();
        assert!(n.lookup_interface("org.mpris.MediaPlayer2.Player").is_some());
        assert!(gio::DBusNodeInfo::for_xml(SOVELLUS_XML).unwrap().lookup_interface(SOVELLUS).is_some());
    }
}
