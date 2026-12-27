//! 0.34.0 (päätös 14.12.2026, vaihtoehto C Linuxilla): mpv sovelluksen omassa ikkunassa, kuten Jellyfin Desktopissa.
//!
//! Sovellus lataa libmpv:n ajon aikana (`libmpv.so.2`, `.so.1`), joten paketti ei riipu tietystä mpv-versiosta: jos
//! kirjastoa ei ole, toisto jatkuu entiseen tapaan erillisessä mpv-ikkunassa. Ikkunan rakenne muutetaan niin, että
//! WebKitin näkymä on GtkOverlayn päällimmäisenä ja sen alla on GtkGLArea, johon mpv piirtää kuvan (render API).
//! Näkymän tausta on läpinäkyvä; toistosivu tekee oman taustansa läpinäkyväksi toiston ajaksi, jolloin kuva näkyy
//! sivun painikkeiden alta.
//!
//! Turvallisuus: toistettavat osoitteet tarkistetaan samoin kuin erillisessä mpv:ssä (vain oma palvelin, http(s)),
//! mpv ei lue käyttäjän asetuksia eikä skriptejä, eikä sille välitetä vapaita valitsimia; komennot ovat rajattu
//! luettelo tarkistetuin arvoin.
#![cfg(target_os = "linux")]

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::{Arc, Mutex, OnceLock};

use gtk::prelude::*;
use libloading::Library;
use serde::{Deserialize, Serialize};
use url::Url;
use webkit2gtk::WebViewExt;

const API_TYPE: c_int = 1;
const OPENGL_INIT_PARAMS: c_int = 2;
const OPENGL_FBO: c_int = 3;
const FLIP_Y: c_int = 4;

const EV_SHUTDOWN: c_int = 1;
const EV_END_FILE: c_int = 7;
const EV_FILE_LOADED: c_int = 8;
const END_EOF: c_int = 0;
const END_ERROR: c_int = 4;

#[repr(C)]
struct RenderParam {
    tyyppi: c_int,
    data: *mut c_void,
}

/// `mpv_opengl_init_params`. Kolmas kenttä (`extra_exts`) oli API 1.x:ssä; 2.x ei lue sitä, joten NULL käy molemmille.
#[repr(C)]
struct GlInit {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    ctx: *mut c_void,
    extra_exts: *const c_char,
}

#[repr(C)]
struct GlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

#[repr(C)]
struct Tapahtuma {
    id: c_int,
    error: c_int,
    reply: u64,
    data: *mut c_void,
}

#[repr(C)]
struct LoppuiTieto {
    reason: c_int,
    error: c_int,
}

type FnCreate = unsafe extern "C" fn() -> *mut c_void;
type FnInit = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnSetStr = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnCommand = unsafe extern "C" fn(*mut c_void, *mut *const c_char) -> c_int;
type FnGetStr = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnDestroy = unsafe extern "C" fn(*mut c_void);
type FnWait = unsafe extern "C" fn(*mut c_void, f64) -> *mut Tapahtuma;
type FnErr = unsafe extern "C" fn(c_int) -> *const c_char;
type FnRcCreate = unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut RenderParam) -> c_int;
type FnRcRender = unsafe extern "C" fn(*mut c_void, *mut RenderParam) -> c_int;
type FnRcUpdateCb = unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void);
type FnRcFree = unsafe extern "C" fn(*mut c_void);
type FnRcUpdate = unsafe extern "C" fn(*mut c_void) -> u64;

struct Api {
    _lib: Library,
    create: FnCreate,
    initialize: FnInit,
    set_option_string: FnSetStr,
    set_property_string: FnSetStr,
    command: FnCommand,
    get_property_string: FnGetStr,
    free: FnFree,
    terminate_destroy: FnDestroy,
    wait_event: FnWait,
    error_string: FnErr,
    rc_create: FnRcCreate,
    rc_render: FnRcRender,
    rc_set_update_callback: FnRcUpdateCb,
    rc_free: FnRcFree,
    rc_update: FnRcUpdate,
}

fn lataa_api() -> Option<Api> {
    for nimi in ["libmpv.so.2", "libmpv.so.1", "libmpv.so"] {
        // SAFETY: kirjaston alustusfunktiot ovat libmpv:n omia; symbolit tarkistetaan alla ennen käyttöä.
        let Ok(lib) = (unsafe { Library::new(nimi) }) else { continue };
        unsafe {
            macro_rules! f {
                ($n:literal) => {
                    match lib.get($n) {
                        Ok(s) => *s,
                        Err(_) => continue,
                    }
                };
            }
            let api = Api {
                create: f!(b"mpv_create\0"),
                initialize: f!(b"mpv_initialize\0"),
                set_option_string: f!(b"mpv_set_option_string\0"),
                set_property_string: f!(b"mpv_set_property_string\0"),
                command: f!(b"mpv_command\0"),
                get_property_string: f!(b"mpv_get_property_string\0"),
                free: f!(b"mpv_free\0"),
                terminate_destroy: f!(b"mpv_terminate_destroy\0"),
                wait_event: f!(b"mpv_wait_event\0"),
                error_string: f!(b"mpv_error_string\0"),
                rc_create: f!(b"mpv_render_context_create\0"),
                rc_render: f!(b"mpv_render_context_render\0"),
                rc_set_update_callback: f!(b"mpv_render_context_set_update_callback\0"),
                rc_free: f!(b"mpv_render_context_free\0"),
                rc_update: f!(b"mpv_render_context_update\0"),
                _lib: lib,
            };
            return Some(api);
        }
    }
    None
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(lataa_api).as_ref()
}

/// mpv-kahva: libmpv:n asiakas-API on säieturvallinen.
#[derive(Clone, Copy)]
struct Kahva(*mut c_void);
unsafe impl Send for Kahva {}
unsafe impl Sync for Kahva {}

#[derive(Default)]
struct Sisainen {
    kaynnissa: bool,
    loppui: bool,
    virhe: Option<String>,
    /// Tiedoston latauduttua lisättävät tekstitykset; `Some(i)` valitsee niistä i:nnen, `None` ei valitse mitään.
    tekstit: Vec<String>,
    valittu_teksti: Option<usize>,
    ei_tekstia: bool,
    /// 0.42.3: tekstitysraita latauksen jälkeen (numero tai "no"), menee edellisten edelle.
    sid: Option<String>,
}

pub struct Upotus {
    api: &'static Api,
    mpv: Kahva,
    sis: Mutex<Sisainen>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Raita {
    id: i64,
    /// Raidan oma nimi tiedostossa (title), jos on.
    nimi: Option<String>,
    kieli: Option<String>,
    /// 0.34.2: koodekki (mpv:n nimi, esim. "truehd", "ac3", "subrip") ja kanavat, jotta sivu voi näyttää raidat
    /// samassa muodossa kuin kohdesivu ("English, TRUEHD 7.1").
    koodekki: Option<String>,
    kanavat: Option<u32>,
    pakotettu: bool,
    ulkoinen: bool,
    valittu: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tila {
    kaynnissa: bool,
    loppui: bool,
    virhe: Option<String>,
    aika: f64,
    kesto: f64,
    tauko: bool,
    puskuroi: bool,
    voimakkuus: f64,
    mykistetty: bool,
    aanet: Vec<Raita>,
    tekstit: Vec<Raita>,
}

/// Toistosivun komennot. Arvot tarkistetaan: luvut äärellisiä ja rajattuja, raitatunnisteet kokonaislukuja.
#[derive(Deserialize)]
#[serde(tag = "laji", content = "arvo", rename_all = "camelCase")]
pub enum Komento {
    Tauko(bool),
    Siirry(f64),
    SiirrySuhteellinen(f64),
    Aani(i64),
    Teksti(i64),
    Voimakkuus(f64),
    Mykistys(bool),
}

impl Upotus {
    /// libmpv ja oma mpv-asiakas. `None`, jos kirjastoa ei ole tai alustus ei onnistu.
    pub fn uusi() -> Option<Arc<Upotus>> {
        if std::env::var_os("DEPLEX_EI_UPOTUSTA").is_some() {
            return None;
        }
        let api = api()?;
        // SAFETY: mpv_create palauttaa uuden kahvan tai NULL.
        let h = unsafe { (api.create)() };
        if h.is_null() {
            return None;
        }
        let u = Upotus { api, mpv: Kahva(h), sis: Mutex::new(Sisainen::default()) };
        let valinnat = [
            ("vo", "libmpv"),
            ("hwdec", "auto-safe"),
            ("keep-open", "no"),
            ("idle", "yes"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("terminal", "no"),
            ("ytdl", "no"),
            ("config", "no"),
            ("load-scripts", "no"),
            ("sub-auto", "no"),
            ("audio-client-name", "Deplex"),
            ("network-timeout", "30"),
        ];
        for (k, v) in valinnat {
            u.aseta_valinta(k, v);
        }
        // Vianetsintä: mpv:n oma loki tiedostoon (DEPLEX_MPV_LOKI=polku).
        if let Some(p) = std::env::var_os("DEPLEX_MPV_LOKI") {
            u.aseta_valinta("log-file", &p.to_string_lossy());
        }
        // SAFETY: kahva on voimassa; mpv_initialize palauttaa < 0 virheessä.
        if unsafe { (api.initialize)(h) } < 0 {
            unsafe { (api.terminate_destroy)(h) };
            return None;
        }
        let u = Arc::new(u);
        let tapahtumat = Arc::clone(&u);
        std::thread::Builder::new().name("deplex-mpv".into()).spawn(move || tapahtumat.kuuntele()).ok()?;
        Some(u)
    }

    fn aseta_valinta(&self, k: &str, v: &str) {
        let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default());
        unsafe { (self.api.set_option_string)(self.mpv.0, k.as_ptr(), v.as_ptr()) };
    }

    fn aseta(&self, k: &str, v: &str) -> Result<(), String> {
        let (ck, cv) = (CString::new(k).map_err(|_| "nimi")?, CString::new(v).map_err(|_| "arvo")?);
        let r = unsafe { (self.api.set_property_string)(self.mpv.0, ck.as_ptr(), cv.as_ptr()) };
        if r < 0 {
            return Err(format!("{k}: {}", self.virheteksti(r)));
        }
        Ok(())
    }

    fn hae(&self, k: &str) -> Option<String> {
        let ck = CString::new(k).ok()?;
        let p = unsafe { (self.api.get_property_string)(self.mpv.0, ck.as_ptr()) };
        if p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { (self.api.free)(p as *mut c_void) };
        Some(s)
    }

    fn luku(&self, k: &str) -> Option<f64> {
        self.hae(k).and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite())
    }

    fn kylla(&self, k: &str) -> bool {
        self.hae(k).as_deref() == Some("yes")
    }

    fn komento(&self, osat: &[&str]) -> Result<(), String> {
        let c: Vec<CString> = osat.iter().map(|s| CString::new(*s).map_err(|_| "komento".to_string())).collect::<Result<_, _>>()?;
        let mut p: Vec<*const c_char> = c.iter().map(|s| s.as_ptr()).collect();
        p.push(std::ptr::null());
        let r = unsafe { (self.api.command)(self.mpv.0, p.as_mut_ptr()) };
        if r < 0 {
            return Err(format!("{}: {}", osat.first().copied().unwrap_or(""), self.virheteksti(r)));
        }
        Ok(())
    }

    fn virheteksti(&self, r: c_int) -> String {
        let p = unsafe { (self.api.error_string)(r) };
        if p.is_null() {
            return r.to_string();
        }
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    fn kuuntele(&self) {
        loop {
            // SAFETY: mpv_wait_event palauttaa aina osoittimen mpv:n omaan tapahtumaan, joka on voimassa seuraavaan kutsuun asti.
            let e = unsafe { &*(self.api.wait_event)(self.mpv.0, -1.0) };
            match e.id {
                EV_SHUTDOWN => return,
                EV_FILE_LOADED => self.tiedosto_ladattu(),
                EV_END_FILE if !e.data.is_null() => {
                    let tieto = unsafe { &*(e.data as *const LoppuiTieto) };
                    let mut s = match self.sis.lock() {
                        Ok(s) => s,
                        Err(_) => continue,
                    };
                    match tieto.reason {
                        END_EOF => {
                            s.kaynnissa = false;
                            s.loppui = true;
                        }
                        END_ERROR => {
                            s.kaynnissa = false;
                            s.virhe = Some(format!("toisto ei onnistunut: {}", self.virheteksti(tieto.error)));
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn tiedosto_ladattu(&self) {
        let (tekstit, valittu, ei, sid) = match self.sis.lock() {
            Ok(mut s) => (std::mem::take(&mut s.tekstit), s.valittu_teksti, s.ei_tekstia, s.sid.take()),
            Err(_) => return,
        };
        // 0.42.3: ytimen laskema raitanumero (`mpvTekstitys`): ensin tiedoston omat raidat, sitten erilliset tiedostot.
        // Erillinen valitaan lisättäessä eikä numerolla, jotta avautumaton tiedosto listan alussa ei siirrä valintaa.
        if let Some(sid) = sid {
            let omia = self.tekstiraitoja();
            let erillinen = sid.parse::<usize>().ok().and_then(|n| n.checked_sub(omia + 1));
            for (i, t) in tekstit.iter().enumerate() {
                let _ = self.komento(&["sub-add", t, if erillinen == Some(i) { "select" } else { "auto" }]);
            }
            if erillinen.is_none() {
                let _ = self.aseta("sid", &sid);
            }
            return;
        }
        for (i, t) in tekstit.iter().enumerate() {
            let lippu = if Some(i) == valittu { "select" } else { "auto" };
            let _ = self.komento(&["sub-add", t, lippu]);
        }
        if ei {
            let _ = self.aseta("sid", "no");
        }
    }

    /// Avatun tiedoston tekstitysraitojen määrä.
    fn tekstiraitoja(&self) -> usize {
        let n = self.luku("track-list/count").unwrap_or(0.0) as usize;
        (0..n.min(200)).filter(|i| self.hae(&format!("track-list/{i}/type")).as_deref() == Some("sub")).count()
    }

    pub fn toista(&self, palvelin: &Url, t: &crate::mpv::Toisto) -> Result<(), String> {
        let url = crate::mpv::sallittu(t.url(), palvelin)?;
        let mut tekstit = Vec::new();
        for s in t.tekstitykset().iter().take(50) {
            tekstit.push(crate::mpv::sallittu(s, palvelin)?);
        }
        let valittu = t.teksti().filter(|&i| i < tekstit.len());
        {
            let mut s = self.sis.lock().map_err(|_| "lukko")?;
            *s = Sisainen { kaynnissa: true, tekstit, valittu_teksti: valittu, ei_tekstia: t.ei_tekstia(), sid: t.sid_valinta(), ..Default::default() };
        }
        let alku = t.alku();
        self.aseta("start", &if alku.is_finite() && alku > 0.0 { format!("{alku:.3}") } else { "none".into() })?;
        self.aseta("aid", &t.aid().filter(|a| (1..=99).contains(a)).map(|a| a.to_string()).unwrap_or_else(|| "auto".into()))?;
        self.aseta("sid", "auto")?;
        self.aseta("force-media-title", &crate::mpv::siisti_otsikko(t.otsikko()))?;
        self.aseta("pause", "no")?;
        self.komento(&["loadfile", &url, "replace"])
    }

    pub fn tila(&self) -> Tila {
        let (kaynnissa, loppui, virhe) = match self.sis.lock() {
            Ok(s) => (s.kaynnissa, s.loppui, s.virhe.clone()),
            Err(_) => (false, false, Some("lukko".into())),
        };
        let mut aanet = Vec::new();
        let mut tekstit = Vec::new();
        let n = self.luku("track-list/count").unwrap_or(0.0) as usize;
        for i in 0..n.min(64) {
            let p = |k: &str| self.hae(&format!("track-list/{i}/{k}"));
            let Some(id) = p("id").and_then(|s| s.parse::<i64>().ok()) else { continue };
            let r = Raita {
                id,
                nimi: p("title").filter(|s| !s.trim().is_empty()),
                kieli: p("lang").filter(|s| !s.trim().is_empty()),
                koodekki: p("codec").filter(|s| !s.trim().is_empty()),
                kanavat: p("demux-channel-count").and_then(|s| s.parse().ok()),
                pakotettu: p("forced").as_deref() == Some("yes"),
                ulkoinen: p("external").as_deref() == Some("yes"),
                valittu: p("selected").as_deref() == Some("yes"),
            };
            match p("type").as_deref() {
                Some("audio") => aanet.push(r),
                Some("sub") => tekstit.push(r),
                _ => {}
            }
        }
        Tila {
            kaynnissa,
            loppui,
            virhe,
            aika: self.luku("time-pos").unwrap_or(0.0),
            kesto: self.luku("duration").unwrap_or(0.0),
            tauko: self.kylla("pause"),
            puskuroi: self.kylla("paused-for-cache") || (kaynnissa && self.kylla("idle-active")),
            voimakkuus: self.luku("volume").unwrap_or(100.0),
            mykistetty: self.kylla("mute"),
            aanet,
            tekstit,
        }
    }

    /// 0.40.0: soitinpaneelin (MPRIS) tarvitsema kevyt tila ilman raitalistaa: (toistaa, tauolla, kohta, kesto,
    /// voimakkuus 0–1). `toistaa` = toisto käynnissä eikä loppunut.
    pub fn paneelin_tila(&self) -> (bool, bool, f64, f64, f64) {
        let (kaynnissa, loppui) = self.sis.lock().map(|s| (s.kaynnissa, s.loppui)).unwrap_or((false, false));
        (
            kaynnissa && !loppui,
            self.kylla("pause"),
            self.luku("time-pos").unwrap_or(0.0),
            self.luku("duration").unwrap_or(0.0),
            (self.luku("volume").unwrap_or(100.0) / 100.0).clamp(0.0, 1.3),
        )
    }

    pub fn ohjaa(&self, k: Komento) -> Result<(), String> {
        let luku = |v: f64, min: f64, max: f64| if v.is_finite() { Ok(v.clamp(min, max)) } else { Err("virheellinen arvo".to_string()) };
        match k {
            Komento::Tauko(b) => self.aseta("pause", if b { "yes" } else { "no" }),
            Komento::Siirry(s) => self.komento(&["seek", &format!("{:.3}", luku(s, 0.0, 1e7)?), "absolute"]),
            Komento::SiirrySuhteellinen(s) => self.komento(&["seek", &format!("{:.3}", luku(s, -1e5, 1e5)?), "relative"]),
            Komento::Aani(id) => self.aseta("aid", &if id > 0 { id.to_string() } else { "no".into() }),
            Komento::Teksti(id) => self.aseta("sid", &if id > 0 { id.to_string() } else { "no".into() }),
            Komento::Voimakkuus(v) => self.aseta("volume", &format!("{:.0}", luku(v, 0.0, 130.0)?)),
            Komento::Mykistys(b) => self.aseta("mute", if b { "yes" } else { "no" }),
        }
    }

    pub fn lopeta(&self) {
        if let Ok(mut s) = self.sis.lock() {
            s.kaynnissa = false;
            s.tekstit.clear();
        }
        let _ = self.komento(&["stop"]);
    }
}

// ---------------------------------------------------------------- piirto (GTK:n pääsäie)

type FnGetIntegerv = unsafe extern "C" fn(u32, *mut c_int);
type FnClearColor = unsafe extern "C" fn(f32, f32, f32, f32);
type FnClear = unsafe extern "C" fn(u32);
type FnBindFramebuffer = unsafe extern "C" fn(u32, u32);
type FnPixelStorei = unsafe extern "C" fn(u32, c_int);
type FnBindBuffer = unsafe extern "C" fn(u32, u32);
type FnViewport = unsafe extern "C" fn(c_int, c_int, c_int, c_int);

struct Piirto {
    alue: gtk::GLArea,
    rc: *mut c_void,
    get_integerv: Option<FnGetIntegerv>,
    clear_color: Option<FnClearColor>,
    clear: Option<FnClear>,
    bind_framebuffer: Option<FnBindFramebuffer>,
    pixel_storei: Option<FnPixelStorei>,
    bind_buffer: Option<FnBindBuffer>,
    viewport: Option<FnViewport>,
}

impl Piirto {
    /// GTK lukee piirtoalueen kehyspuskurin mpv:n jälkeen: palautetaan sidokset ja pakkausasetukset oletuksiin.
    unsafe fn palauta(&self, fbo: c_int, w: c_int, h: c_int) {
        if let Some(f) = self.bind_framebuffer {
            f(0x8D40, fbo as u32); // GL_FRAMEBUFFER
        }
        if let Some(f) = self.bind_buffer {
            f(0x88EB, 0); // GL_PIXEL_PACK_BUFFER
            f(0x88EC, 0); // GL_PIXEL_UNPACK_BUFFER
        }
        if let Some(f) = self.pixel_storei {
            f(0x0D05, 4); // GL_PACK_ALIGNMENT
            f(0x0D02, 0); // GL_PACK_ROW_LENGTH
            f(0x0CF5, 4); // GL_UNPACK_ALIGNMENT
            f(0x0CF2, 0); // GL_UNPACK_ROW_LENGTH
            for nimi in [0x0CF3u32, 0x0CF4, 0x0D03, 0x0D04, 0x806D, 0x806E, 0x0CF0, 0x0CF1, 0x0D00, 0x0D01] {
                // UNPACK/PACK SKIP_ROWS, SKIP_PIXELS, SKIP_IMAGES, IMAGE_HEIGHT, SWAP_BYTES, LSB_FIRST
                f(nimi, 0);
            }
        }
        if let Some(f) = self.viewport {
            f(0, 0, w, h);
        }
        // GTK:n oma kuvan siirto olettaa oletustilan: tekstuuriyksikkö 0, ei ohjelmaa, ei sekoitusta tai leikkausta.
        if let Some(f) = gl_funktio::<unsafe extern "C" fn(u32)>(c"glActiveTexture") {
            f(0x84C0); // GL_TEXTURE0
        }
        if let Some(f) = gl_funktio::<unsafe extern "C" fn(u32, u32)>(c"glBindTexture") {
            f(0x0DE1, 0); // GL_TEXTURE_2D
        }
        if let Some(f) = gl_funktio::<unsafe extern "C" fn(u32)>(c"glUseProgram") {
            f(0);
        }
        if let Some(f) = gl_funktio::<unsafe extern "C" fn(u32)>(c"glBindVertexArray") {
            f(0);
        }
        if let Some(f) = gl_funktio::<unsafe extern "C" fn(u32, u32)>(c"glBindBuffer") {
            f(0x8892, 0); // GL_ARRAY_BUFFER
        }
        if let Some(f) = gl_funktio::<unsafe extern "C" fn(u32)>(c"glDisable") {
            for kyky in [0x0BE2u32, 0x0C11, 0x8DB9, 0x0B71, 0x0B90] {
                // BLEND, SCISSOR_TEST, FRAMEBUFFER_SRGB, DEPTH_TEST, STENCIL_TEST
                f(kyky);
            }
        }
        if let Some(f) = gl_funktio::<unsafe extern "C" fn(u8, u8, u8, u8)>(c"glColorMask") {
            f(1, 1, 1, 1);
        }
    }
}

thread_local! {
    static PIIRTO: RefCell<Option<Piirto>> = const { RefCell::new(None) };
}

struct GlKirjastot {
    egl: Option<Library>,
    glx: Option<Library>,
}

fn gl_kirjastot() -> &'static GlKirjastot {
    static K: OnceLock<GlKirjastot> = OnceLock::new();
    K.get_or_init(|| GlKirjastot {
        egl: unsafe { Library::new("libEGL.so.1") }.ok(),
        glx: unsafe { Library::new("libGL.so.1") }.ok(),
    })
}

/// OpenGL-funktioiden haku GTK:n piirtokontekstista. GTK 3 käyttää X11:llä GLX:ää ja Waylandilla EGL:ää. GLX
/// tarkistetaan ensin: WebKit voi pitää samassa säikeessä omaa EGL-kontekstiaan voimassa, ja jos funktiot
/// haettaisiin silloin EGL:n kautta, mpv piirtäisi WebKitin kontekstiin ja video jäisi mustaksi.
unsafe extern "C" fn hae_gl(_ctx: *mut c_void, nimi: *const c_char) -> *mut c_void {
    type Nykyinen = unsafe extern "C" fn() -> *mut c_void;
    type Hae = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    let k = gl_kirjastot();
    if let Some(glx) = &k.glx {
        if let (Ok(nyk), Ok(hae)) = (glx.get::<Nykyinen>(b"glXGetCurrentContext\0"), glx.get::<Hae>(b"glXGetProcAddressARB\0")) {
            if !nyk().is_null() {
                return hae(nimi);
            }
        }
    }
    if let Some(egl) = &k.egl {
        if let Ok(hae) = egl.get::<Hae>(b"eglGetProcAddress\0") {
            return hae(nimi);
        }
    }
    std::ptr::null_mut()
}

/// Onko nykyinen OpenGL-konteksti ohjelmallinen (ei näytönohjainta).
fn ohjelmallinen_gl() -> bool {
    // SAFETY: konteksti on voimassa (kutsutaan realize-käsittelijästä make_currentin jälkeen).
    let Some(hae) = (unsafe { gl_funktio::<unsafe extern "C" fn(u32) -> *const c_char>(c"glGetString") }) else { return false };
    let p = unsafe { hae(0x1F01) }; // GL_RENDERER
    if p.is_null() {
        return false;
    }
    let nimi = unsafe { CStr::from_ptr(p) }.to_string_lossy().to_lowercase();
    ["llvmpipe", "softpipe", "swrast", "swiftshader", "software rasterizer"].iter().any(|n| nimi.contains(n))
}

unsafe fn gl_funktio<T: Copy>(nimi: &CStr) -> Option<T> {
    let p = hae_gl(std::ptr::null_mut(), nimi.as_ptr());
    if p.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy::<*mut c_void, T>(&p))
    }
}

unsafe extern "C" fn paivitys(_: *mut c_void) {
    // mpv kutsuu tätä omasta säikeestään: piirtopyyntö GTK:n pääsäikeeseen.
    glib::idle_add_once(|| {
        PIIRTO.with(|p| {
            if let Some(p) = p.borrow().as_ref() {
                p.alue.queue_render();
            }
        })
    });
}

/// Liittää mpv:n piirtoalueen pääikkunan WebKit-näkymän alle. Kutsutaan kerran ikkunan luonnin jälkeen.
pub fn asenna(ikkuna: &tauri::WebviewWindow, upotus: Arc<Upotus>) -> Result<(), String> {
    ikkuna
        .with_webview(move |pw| {
            let wv = pw.inner();
            let Some(vanhempi) = wv.parent().and_then(|p| p.downcast::<gtk::Box>().ok()) else {
                eprintln!("upotus: WebKit-näkymän vanhempi ei ole GtkBox");
                return;
            };
            let paikka = vanhempi.children().iter().position(|c| c == wv.upcast_ref::<gtk::Widget>()).unwrap_or(0);
            vanhempi.remove(&wv);
            let pinta = gtk::Overlay::new();
            let alue = gtk::GLArea::new();
            alue.set_auto_render(false);
            alue.set_has_alpha(false);
            alue.set_hexpand(true);
            alue.set_vexpand(true);
            pinta.add(&alue);
            pinta.add_overlay(&wv);
            wv.set_hexpand(true);
            wv.set_vexpand(true);
            wv.set_background_color(&gtk::gdk::RGBA::new(0.0, 0.0, 0.0, 0.0));
            vanhempi.pack_start(&pinta, true, true, 0);
            vanhempi.reorder_child(&pinta, paikka as i32);

            let u = Arc::clone(&upotus);
            alue.connect_realize(move |alue| {
                alue.make_current();
                if alue.error().is_some() {
                    eprintln!("upotus: OpenGL-kontekstia ei saatu");
                    return;
                }
                let tyyppi = CString::new("opengl").unwrap_or_default();
                let mut init = GlInit { get_proc_address: hae_gl, ctx: std::ptr::null_mut(), extra_exts: std::ptr::null() };
                let mut param = [
                    RenderParam { tyyppi: API_TYPE, data: tyyppi.as_ptr() as *mut c_void },
                    RenderParam { tyyppi: OPENGL_INIT_PARAMS, data: &mut init as *mut GlInit as *mut c_void },
                    RenderParam { tyyppi: 0, data: std::ptr::null_mut() },
                ];
                let mut rc: *mut c_void = std::ptr::null_mut();
                let r = unsafe { (u.api.rc_create)(&mut rc, u.mpv.0, param.as_mut_ptr()) };
                if r < 0 || rc.is_null() {
                    eprintln!("upotus: mpv:n piirtoyhteys ei onnistunut: {}", u.virheteksti(r));
                    return;
                }
                unsafe { (u.api.rc_set_update_callback)(rc, Some(paivitys), std::ptr::null_mut()) };
                // Ohjelmallinen OpenGL (llvmpipe ym., esim. virtuaalikoneet ja koneet ilman näytönohjaimen
                // ajuria): mpv:n välipuskureita käyttävä piirto tuotti siinä ajoittain pelkkää mustaa. Suora
                // piirto (gpu-dumb-mode) on lisäksi kevyempi suorittimelle. Näytönohjaimella täysi laatu.
                if ohjelmallinen_gl() {
                    u.aseta_valinta("gpu-dumb-mode", "yes");
                }
                let p = Piirto {
                    alue: alue.clone(),
                    rc,
                    get_integerv: unsafe { gl_funktio(c"glGetIntegerv") },
                    clear_color: unsafe { gl_funktio(c"glClearColor") },
                    clear: unsafe { gl_funktio(c"glClear") },
                    bind_framebuffer: unsafe { gl_funktio(c"glBindFramebuffer") },
                    pixel_storei: unsafe { gl_funktio(c"glPixelStorei") },
                    bind_buffer: unsafe { gl_funktio(c"glBindBuffer") },
                    viewport: unsafe { gl_funktio(c"glViewport") },
                };
                PIIRTO.with(|t| *t.borrow_mut() = Some(p));
            });

            let u = Arc::clone(&upotus);
            alue.connect_render(move |alue, _| {
                PIIRTO.with(|t| {
                    let t = t.borrow();
                    let Some(p) = t.as_ref() else { return };
                    let mut fbo: c_int = 0;
                    if let Some(f) = p.get_integerv {
                        unsafe { f(0x8CA6, &mut fbo) }; // GL_DRAW_FRAMEBUFFER_BINDING
                    }
                    let skaala = alue.scale_factor();
                    let mut kehys = GlFbo { fbo, w: alue.allocated_width() * skaala, h: alue.allocated_height() * skaala, internal_format: 0 };
                    let mut kaanna: c_int = 1;
                    let mut param = [
                        RenderParam { tyyppi: OPENGL_FBO, data: &mut kehys as *mut GlFbo as *mut c_void },
                        RenderParam { tyyppi: FLIP_Y, data: &mut kaanna as *mut c_int as *mut c_void },
                        RenderParam { tyyppi: 0, data: std::ptr::null_mut() },
                    ];
                    let kaynnissa = u.sis.lock().map(|s| s.kaynnissa).unwrap_or(false);
                    if kaynnissa {
                        // mpv vaatii päivityskyselyn ennen piirtoa (render.h: update callback → mpv_render_context_update).
                        unsafe {
                            p.palauta(kehys.fbo, kehys.w, kehys.h);
                            (u.api.rc_update)(p.rc);
                            (u.api.rc_render)(p.rc, param.as_mut_ptr());
                            p.palauta(kehys.fbo, kehys.w, kehys.h);
                        }
                    } else if let (Some(cc), Some(c)) = (p.clear_color, p.clear) {
                        unsafe {
                            cc(0.0, 0.0, 0.0, 1.0);
                            c(0x4000); // GL_COLOR_BUFFER_BIT
                        }
                    }
                });
                glib::Propagation::Stop
            });

            let u = Arc::clone(&upotus);
            alue.connect_unrealize(move |alue| {
                alue.make_current();
                PIIRTO.with(|t| {
                    if let Some(p) = t.borrow_mut().take() {
                        unsafe { (u.api.rc_free)(p.rc) };
                    }
                });
            });
            pinta.show_all();
        })
        .map_err(|e| e.to_string())
}

impl Drop for Upotus {
    fn drop(&mut self) {
        unsafe { (self.api.terminate_destroy)(self.mpv.0) };
    }
}

/// Piirtoalue uudelleen piirrettäväksi (esim. toiston loputtua, jotta viimeinen kuva ei jää näkyviin).
pub fn piirra_uudelleen() {
    PIIRTO.with(|p| {
        if let Some(p) = p.borrow().as_ref() {
            p.alue.queue_render();
        }
    });
}
