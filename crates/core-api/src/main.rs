//! deplex: Deplex-mediapalvelimen ydin (entinen media-ydin).
//!
//! Kirjautuminen Authentikin kautta (BFF), profiilit ja PIN, Jellyfin
//! päättömänä moottorina, allekirjoitetut striimit ja käyttöliittymän tarjoilu.

mod admin;
mod arviot;
mod asetukset;
mod auth;
mod alkuteema;
mod avatar;
mod avustaja;
mod cast;
mod config;
mod crypto;
mod db;
mod error;
mod etatoisto;
mod esimerkki;
mod etusivu;
mod ilmoitus;
mod images;
mod invite;
mod palautus;
mod jarjestelma;
mod henkilot;
mod jellyfin;
mod kohtaukset;
mod kokoelmat;
mod kioski;
mod kirjastot;
mod kuvat;
mod laite;
mod verkkosiirto;
mod linkkikortit;
mod ulkoasut;
mod tekoaly;
mod kielimalli;
mod local;
mod loki;
mod live;
mod livetv;
mod omat;
mod omat_jako;
mod omat_opas;
mod omat_sarjat;
mod omat_tallennus;
mod matrix;
mod lataus;
mod julkaisutiedot;
mod matkaversio;
mod lisamateriaalit;
mod media;
mod microdvd;
mod modules;
mod music;
mod nakyma;
mod pin;
mod avain;
mod playback;
mod profiles;
mod proxy;
mod reuna;
mod puuttuvat;
mod ilme;
mod sarjat;
mod segmentit;
mod pelit;
mod radio;
mod radio_osio;
mod seerr;
mod setup;
mod state;
mod tilastot;
mod stream;
mod suositukset;
mod tallenne;
mod tekstisiirto;
mod tekstitys;
mod toiveet;
mod trickplay;
mod tunnistus;
mod uutuudet;
mod tvpaivitys;
mod osoite;
mod varmuuskopio;
mod versiot;
mod virittimet;
mod web;
mod paivitykset;
mod pakkaus;
mod yksityinen;
mod yksityisyys;

use std::{process::ExitCode, time::Duration};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::{get, post},
};
use serde_json::json;
use tower_http::trace::TraceLayer;
use tracing::Span;

use crate::{
    config::Config,
    crypto::Keys,
    jellyfin::Jellyfin,
    modules::Modules,
    state::{AppState, Inner, SessionCache},
    web::WebAssets,
};

/// Loki stdoutiin (docker logs) ja lisäksi tiedostoon, jos `DEPLEX_LOG_DIR` on asetettu:
/// `DEPLEX_LOG_DIR/deplex.log.YYYY-MM-DD`, päivittäin vaihtuva, 14 tiedostoa säilytetään. Kontin uudelleenluonti
/// tyhjentää `docker logs` -historian; tiedosto liitetyssä kansiossa säilyy. Palauttaa kahvan, jota on
/// pidettävä elossa ohjelman loppuun asti (taustakirjoittaja tyhjentää puskurin, kun kahva pudotetaan).
fn init_tracing() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::{EnvFilter, Layer, fmt, fmt::writer::MakeWriterExt, layer::SubscriberExt, util::SubscriberInitExt};
    let filter = config::env("DEPLEX_LOG").and_then(|v| EnvFilter::try_new(v).ok()).unwrap_or_else(|| EnvFilter::new("info,sqlx=warn,tower_http=info"));
    let text = config::env("DEPLEX_LOG_FORMAT").as_deref() == Some("text");
    let file = config::env("DEPLEX_LOG_DIR").map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).and_then(|dir| {
        match tracing_appender::rolling::Builder::new().rotation(tracing_appender::rolling::Rotation::DAILY).filename_prefix("deplex.log").max_log_files(14).build(&dir) {
            Ok(a) => Some((dir, tracing_appender::non_blocking(a))),
            Err(e) => {
                eprintln!("DEPLEX_LOG_DIR {dir}: lokitiedostoa ei voi avata ({e}); loki vain stdoutiin");
                None
            }
        }
    });
    // 0.35.0: sama suodatin kaikille; `loki::Kerros` kopioi tapahtumat ylläpidon lokinäkymään (muistiin).
    let (kansio, guard, out): (Option<String>, Option<tracing_appender::non_blocking::WorkerGuard>, fmt::writer::BoxMakeWriter) = match file {
        Some((dir, (writer, guard))) => (Some(dir), Some(guard), fmt::writer::BoxMakeWriter::new(std::io::stdout.and(writer))),
        None => (None, None, fmt::writer::BoxMakeWriter::new(std::io::stdout)),
    };
    let muoto = if text {
        fmt::layer().with_writer(out).boxed()
    } else {
        fmt::layer().json().with_current_span(false).with_writer(out).boxed()
    };
    tracing_subscriber::registry().with(filter).with(muoto).with(loki::Kerros).init();
    if let Some(dir) = kansio {
        tracing::info!(kansio = %dir, "loki myös tiedostoon");
    }
    guard
}

/// Lokissa ei näy striimien allekirjoituksia eikä kyselyparametreja.
fn redacted_path(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("/stream/") {
        let tail = rest.split_once('/').map(|(_, t)| t).unwrap_or("");
        return format!("/stream/…/{tail}");
    }
    // beta.43.1: pariliitoskoodi (10 min voimassa) ei lokiin.
    if let Some(rest) = path.strip_prefix("/api/laite/pariliitos/") {
        if !rest.is_empty() {
            return "/api/laite/pariliitos/…".to_string();
        }
    }
    path.to_string()
}

/// Dockerin terveystarkistus: kuvassa ei ole curlia, joten binääri tarkistaa itse.
fn healthcheck() -> ExitCode {
    use std::io::{Read, Write};
    let listen = config::env("DEPLEX_LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into());
    let port = listen.rsplit(':').next().unwrap_or("8080");
    let addr = format!("127.0.0.1:{port}");
    let result = (|| -> std::io::Result<bool> {
        let mut s = std::net::TcpStream::connect_timeout(&addr.parse().map_err(std::io::Error::other)?, Duration::from_secs(3))?;
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        s.write_all(b"GET /readyz HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
        let mut buf = [0u8; 64];
        let n = s.read(&mut buf)?;
        Ok(std::str::from_utf8(&buf[..n]).unwrap_or("").starts_with("HTTP/1.0 200") || std::str::from_utf8(&buf[..n]).unwrap_or("").starts_with("HTTP/1.1 200"))
    })();
    if matches!(result, Ok(true)) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

async fn healthz() -> &'static str {
    "ok"
}

async fn readyz(State(state): State<AppState>) -> impl IntoResponse {
    match sqlx::query_scalar::<_, i32>("select 1").fetch_one(&state.db).await {
        Ok(_) => (StatusCode::OK, "ok"),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "tietokanta ei vastaa"),
    }
}

async fn config_public(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "appName": state.cfg.app_name,
        "version": env!("CARGO_PKG_VERSION"),
        "wishes": state.seerr.is_some(),
        "missingEpisodes": state.sonarr.is_some(),
        // beta.44: pelivirta (RomM) käytössä → profiilieditori näyttää lapsen pelirivien asetuksen.
        "games": state.romm.is_some(),
        // 1.8: kappaletoiveet Radiopajaan (ei lapsiprofiileille).
        // Deplex 0.15: kappaletoiveet vain, kun nauhoitus on käytössä (DEPLEX_RADIO_RECORDING).
        "songWishes": state.radio.as_ref().is_some_and(|r| r.recording),
        "radio": state.radio.is_some(),
        // Deplex 0.15: osiot erikseen valittavissa.
        "radioLive": state.radio.as_ref().is_some_and(|r| r.live),
        "radioPodcasts": state.radio.as_ref().is_some_and(|r| r.podcasts),
        // 1.10: Kuvat-osio (Immich) käytössä; kuka sen näkee, kerrotaan /api/me:n kentässä `kuvat`.
        "photos": state.immich.is_some(),
        // 0.28.0: matkaversiot (offline-katselu).
        "matka": matkaversio::kaytossa(&state),
        "subtitleSearch": state.tekstitys.is_some(),
        // beta.26: selain kysyy julkisen osoitteensa täältä ennen televisiolistaa (cast mesh-laitteelta).
        "osoitepalvelu": state.osoite.url(),
        // Deplex 0.3: ylläpidon kytkimet ja sovellusten latauslinkit.
        "features": jarjestelma::julkiset(&state),
    }))
}

fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/config", get(config_public))
        // 0.29.0: julkaisutiedot sovellusten päivitysilmoitukseen (ei istuntoa: samat tiedot kuin julkisilla sivuilla).
        .route("/julkaisutiedot", get(julkaisutiedot::hae))
        // Paikalliset tilit ja asennusvelho (J3)
        .route("/auth/methods", get(local::methods))
        .route("/auth/local/login", post(local::login))
        .route("/auth/local/reauth", post(local::reauth))
        .route("/auth/local/password", post(local::change_password))
        .route("/auth/local/status", get(local::status))
        .route("/auth/local/totp/setup", post(local::totp_setup))
        .route("/auth/local/totp/confirm", post(local::totp_confirm))
        .route("/auth/local/totp/disable", post(local::totp_disable))
        .route("/setup/status", get(setup::status))
        .route("/setup/start", post(setup::start))
        .route("/setup/admin", post(setup::admin))
        .route("/setup/folders", get(setup::folders))
        .route("/setup/libraries", post(setup::libraries))
        .route("/setup/finish", post(setup::finish))
        .route("/invite/{token}", get(invite::lookup))
        .route("/invite/{token}/accept", post(invite::accept))
        .route("/admin/invites", get(invite::list).post(invite::create))
        .route("/admin/invites/{id}", axum::routing::delete(invite::delete))
        .route("/admin/accounts/{id}", axum::routing::delete(invite::delete_account))
        .route("/admin/accounts/{id}/reset-link", post(palautus::luo_linkki))
        // 0.33.0: varmuuskopio ylläpidosta (kanta ja avaimet yhtenä tiedostona).
        .route("/admin/backup", get(varmuuskopio::tila).post(varmuuskopio::lataa))
        .route("/auth/local/reset/{token}", get(palautus::tiedot).post(palautus::aseta))
        .route("/me", get(profiles::me))
        .route("/me/prefs", axum::routing::patch(profiles::prefs))
        .route("/me/soitin", get(asetukset::hae).put(asetukset::aseta))
        .route("/me/etusivu", get(etusivu::hae).put(etusivu::aseta).delete(etusivu::palauta))
        // 1.3: uutuusilmoitukset (profiilin valinnat, tämän puhelimen tilaus, puhelimen poisto)
        .route("/me/uutuudet", get(uutuudet::hae).put(uutuudet::aseta))
        .route("/me/uutuudet/laite", axum::routing::put(uutuudet::laite_paalle).delete(uutuudet::laite_pois))
        .route("/me/uutuudet/laitteet/{id}", axum::routing::delete(uutuudet::laite_poista))
        // 1.4: oma arvio (kohteen tunniste rungossa, ei polussa: ei pyyntölokiin) ja yksityisyys
        .route("/me/arvio", axum::routing::put(arviot::aseta))
        .route("/me/yksityisyys", get(yksityisyys::hae).put(yksityisyys::aseta))
        .route("/me/yksityisyys/poista", post(yksityisyys::poista_oma))
        .route("/profiles", get(profiles::list).post(profiles::create))
        .route("/profiles/{id}", axum::routing::patch(profiles::update).delete(profiles::delete))
        .route("/profiles/{id}/pin", post(profiles::set_pin))
        // 1.4: lapsiprofiilin yksityisyys (tilin pääprofiili, tuore PIN)
        .route("/profiles/{id}/yksityisyys", get(yksityisyys::hae_lapsi).put(yksityisyys::aseta_lapsi))
        .route("/profiles/{id}/yksityisyys/poista", post(yksityisyys::poista_lapsi))
        .route("/profiles/{id}/avatar", get(avatar::get).put(avatar::put).delete(avatar::delete))
        .route("/session/profile", post(profiles::select).delete(profiles::deselect))
        .route("/session/pin", post(profiles::verify))
        // beta.58: profiilin avaus pääsyavaimella (Face ID, sormenjälki).
        .route("/session/profile/avain", post(avain::avaus_alku))
        .route("/profiles/{id}/avaimet", get(avain::lista).post(avain::lisaa))
        .route("/profiles/{id}/avaimet/alku", post(avain::lisays_alku))
        .route("/profiles/{id}/avaimet/{avain}", axum::routing::delete(avain::poista))
        .route("/libraries", get(media::libraries))
        .route("/home", get(media::home))
        .route("/items", get(media::items))
        // 0.43.0: television kirjasto: järjestys, kategoria ja ikäryhmä.
        .route("/nakyma/{id}", get(nakyma::sivu))
        .route("/nakyma/{id}/valinnat", get(nakyma::valinnat))
        .route("/items/{id}", get(media::item))
        .route("/items/{id}/next", get(media::next))
        // 0.41.0: ääniraidan valinta muistiin (sovelluksen ikkunatoisto vaihtaa raidan itse).
        .route("/items/{id}/aanivalinta", axum::routing::put(playback::muista_aanivalinta))
        .route("/items/{id}/lataus", get(lataus::hae))
        // 0.28.0: matkaversiot (offline-katselu).
        .route("/items/{id}/matka", get(matkaversio::tila).post(matkaversio::pyyda))
        .route("/matka/{avain}/video", get(matkaversio::video).head(matkaversio::video))
        .route("/matka/{avain}/teksti/{n}", get(matkaversio::teksti))
        .route("/matka/{avain}/linkit", get(matkaversio::linkit))
        .route("/admin/matka", get(matkaversio::admin))
        .route("/admin/matka/{avain}", axum::routing::delete(matkaversio::admin_poista))
        .route("/items/{id}/played", post(media::mark_played).delete(media::mark_unplayed))
        .route("/items/{id}/favorite", post(media::add_favorite).delete(media::remove_favorite))
        .route("/items/{id}/trailer", get(toiveet::trailer))
        .route("/items/{id}/segmentit", get(segmentit::hae))
        // 1.5: lisämateriaalit (kirjasto ja TMDb:n YouTube-videot) ja kohtaukset (luvut tai 5 min välein).
        .route("/items/{id}/lisamateriaalit", get(lisamateriaalit::hae))
        .route("/lisamateriaalit/kuva/{id}", get(lisamateriaalit::kuva))
        .route("/items/{id}/kohtaukset", get(kohtaukset::hae))
        // 1.1: kirjaston elokuvan tai sarjan tunnistuksen korjaus (aikuisen profiili) ja ylläpidon lista.
        .route("/items/{id}/tunnistus", post(tunnistus::korjaa).delete(tunnistus::peru))
        .route("/items/{id}/tunnistus/haku", get(tunnistus::haku))
        .route("/admin/tunnistukset", get(tunnistus::admin_lista))
        .route("/items/{id}/trickplay", get(trickplay::tiedot))
        .route("/items/{id}/trickplay/{leveys}/{arkki}", get(trickplay::arkki))
        // beta.48: alkuteema (Media-tunnus, omat videot, tiedotekortit) ennen elokuvaa ja sarjan ensimmäistä jaksoa.
        .route("/items/{id}/alkuteema", get(alkuteema::paatos))
        .route("/alkuteemat/{id}/video", get(alkuteema::video).head(alkuteema::video))
        .route("/admin/alkuteemat", get(alkuteema::admin_tila))
        .route("/admin/alkuteemat/oletus", axum::routing::put(alkuteema::admin_oletus))
        .route(
            "/admin/alkuteemat/videot",
            post(alkuteema::admin_lisaa_video).layer(DefaultBodyLimit::max(alkuteema::MAX_KOKO + 64 * 1024)),
        )
        .route("/admin/alkuteemat/videot/{id}", axum::routing::patch(alkuteema::admin_muuta_video).delete(alkuteema::admin_poista_video))
        .route("/admin/alkuteemat/kortit", post(alkuteema::admin_lisaa_kortti))
        .route("/admin/alkuteemat/kortit/{id}", axum::routing::put(alkuteema::admin_muuta_kortti).delete(alkuteema::admin_poista_kortti))
        .route("/items/{id}/tekstitykset", get(tekstitys::lista).post(tekstitys::lisaa))
        .route("/items/{id}/tekstitykset/haku", get(tekstitys::hae))
        .route("/items/{id}/tekstitykset/tiedosto", post(tekstitys::tiedosto).layer(DefaultBodyLimit::max(2 * 1024 * 1024 + 64 * 1024)))
        .route("/items/{id}/tekstitykset/{lisays}", axum::routing::delete(tekstitys::poista))
        .route("/shows/{id}/seasons", get(media::seasons))
        .route("/shows/{id}/episodes", get(media::episodes))
        .route("/shows/{id}/puuttuvat", get(puuttuvat::lista).post(puuttuvat::pyyda))
        .route("/genres", get(media::genres))
        // 1.2: henkilösivut, kirjaston suodattimet ja kokoelmat.
        .route("/people/{id}", get(henkilot::henkilo))
        .route("/suodattimet", get(media::suodattimet))
        .route("/kokoelmat", get(kokoelmat::lista))
        .route("/kokoelmat/{id}", get(kokoelmat::kokoelma))
        .route("/music/albums", get(music::albums))
        .route("/music/albums/{id}", get(music::album))
        .route("/music/artists", get(music::artists))
        .route("/music/artists/{id}", get(music::artist))
        .route("/music/tracks", get(music::tracks))
        .route("/search", get(media::search))
        // Toiveet (beta.18): Seerr hoitaa Radarrin ja Sonarrin.
        .route("/toiveet", post(toiveet::create))
        .route("/toiveet/haku", get(toiveet::search))
        .route("/toiveet/kuva/{size}/{file}", get(toiveet::poster))
        // beta.19: omat toiveet, ilmoitukset toivojalle ja ylläpito (Asetukset → Toiveet).
        .route("/toiveet/omat", get(toiveet::own))
        .route("/toiveet/ilmoitukset", get(toiveet::notices))
        .route("/toiveet/ilmoitukset/kuittaa", post(toiveet::ack))
        .route("/admin/toiveet", get(toiveet::admin_list))
        .route("/admin/tilastot", get(tilastot::stats))
        .route("/admin/tilastot/historia", get(tilastot::history))
        // beta.69: Live-tilanne (Ylläpito → Live): määrät nyt ja käyrät, ei kuka eikä mitä.
        .route("/admin/live", get(live::nyt))
        .route("/admin/live/historia", get(live::historia))
        // 0.41.0: toistotavat ja muunnoksen syyt (ei kuka eikä mitä).
        .route("/admin/live/toistotavat", get(live::toistotavat))
        .route("/admin/toiveet/{id}/hyvaksy", post(toiveet::admin_approve))
        .route("/admin/toiveet/{id}/hylkaa", post(toiveet::admin_decline))
        // 1.8: kappaletoiveet Radiopajaan (toivojan reitit ja ylläpito: nettihaun lupa tai hylkäys).
        .route("/radiotoiveet", post(radio::create))
        .route("/radiotoiveet/omat", get(radio::own))
        .route("/admin/radiotoiveet", get(radio::admin_list))
        .route("/admin/radiotoiveet/{id}/salli", post(radio::admin_allow))
        .route("/admin/radiotoiveet/{id}/hylkaa", post(radio::admin_decline))
        // 1.10: Kuvat (Immich): tila ja avain, aikajana, muistot, albumit, henkilöt, kuvien ja videoiden välitys,
        // muiden profiilien albumiluvat.
        .route("/kuvat", get(kuvat::tila))
        .route("/kuvat/avain", axum::routing::put(kuvat::aseta_avain).delete(kuvat::poista_avain))
        .route("/kuvat/muistot", get(kuvat::muistot))
        .route("/kuvat/aikajana", get(kuvat::aikajana))
        .route("/kuvat/aikajana/kuukausi", get(kuvat::aikajana_kuukausi))
        .route("/kuvat/albumit", get(kuvat::albumit))
        .route("/kuvat/albumit/{id}", get(kuvat::albumi))
        .route("/kuvat/henkilot", get(kuvat::henkilot))
        .route("/kuvat/henkilot/{id}/kuva", get(kuvat::henkilon_kuva))
        .route("/kuvat/kuva/{id}", get(kuvat::kuva))
        .route("/kuvat/video/{id}", get(kuvat::video))
        .route("/kuvat/profiilit", get(kuvat::profiilit))
        .route("/kuvat/profiilit/{id}", axum::routing::put(kuvat::aseta_profiili))
        // 1.9: Radiopaja-osio (live-radio, podcastit, lisäyspyynnöt; vain aikuisille) ja ylläpidon hyväksynnät.
        .route("/radio/opas", get(radio_osio::opas))
        .route("/radio/kanavat", post(radio_osio::lisaa_kanava))
        .route("/radio/kanavat/haku", post(radio_osio::haku))
        .route("/radio/kanavat/{id}/kuuntele", get(radio_osio::kuuntele))
        .route("/radio/podcastit", get(radio_osio::podcastit).post(radio_osio::lisaa_podcast))
        .route("/radio/podcastit/{id}/jaksot", get(radio_osio::jaksot))
        .route("/radio/podcastit/{id}/kansi", get(radio_osio::kansi))
        .route("/radio/jaksot/{id}/aani", get(radio_osio::aani))
        .route("/radio/jaksot/{id}/kohta", axum::routing::put(radio_osio::kohta))
        .route("/radio/pyynnot", get(radio_osio::pyynnot))
        .route("/admin/radiolahteet", get(radio_osio::admin_list))
        .route("/admin/radiolahteet/{id}/hyvaksy", post(radio_osio::admin_approve))
        .route("/admin/radiolahteet/{id}/hylkaa", post(radio_osio::admin_decline))
        .route("/admin/radio/kanavat/{id}", axum::routing::delete(radio_osio::admin_remove_channel))
        .route("/admin/radio/podcastit/{id}", axum::routing::delete(radio_osio::admin_remove_podcast))
        .route("/playback/{id}", post(playback::start))
        .route("/playback/report", post(playback::report))
        .route("/modules", get(modules::list))
        .route("/livetv/status", get(livetv::status))
        // 0.6.0: esimerkkikanavan lista ja opas Jellyfinille (404, kun esimerkki ei ole käytössä).
        .route("/livetv/esimerkki.m3u", get(esimerkki::lista))
        .route("/livetv/esimerkki.xml", get(esimerkki::opas))
        .route("/livetv/channels", get(livetv::channels))
        .route("/livetv/guide", get(livetv::guide))
        .route("/livetv/programs/{id}", get(livetv::program))
        .route("/livetv/timers", get(livetv::timers).post(livetv::create_timer))
        .route("/livetv/timers/{id}", axum::routing::delete(livetv::delete_timer))
        .route("/livetv/series-timers", post(livetv::create_series_timer))
        .route("/livetv/series-timers/{id}", axum::routing::delete(livetv::delete_series_timer))
        .route("/livetv/recordings", get(livetv::recordings))
        .route("/livetv/recordings/{id}", axum::routing::delete(livetv::delete_recording))
        // beta.61: tallenteen tunnistus elokuvaksi ja sen korjaus.
        .route("/livetv/recordings/{id}/tunnistus", axum::routing::put(tallenne::aseta).delete(tallenne::poista))
        .route("/livetv/recordings/{id}/tunnistus/haku", get(tallenne::haku))
        .route("/livetv/play/{id}", post(livetv::play))
        .route("/livetv/stop", post(livetv::stop))
        // beta.27: omat kanavat (tilin pääprofiili)
        .route("/livetv/omat", get(omat::tila))
        .route("/livetv/omat/lahteet", post(omat::lisaa_lahde))
        .route("/livetv/omat/lahteet/{id}", axum::routing::delete(omat::poista_lahde))
        .route("/livetv/omat/lahteet/{id}/kanavat", get(omat::lahteen_kanavat))
        .route("/livetv/omat/lahteet/{id}/valinnat", axum::routing::put(omat::valitse))
        .route("/livetv/omat/lahteet/{id}/paivita", post(omat::paivita_lahde))
        .route("/livetv/omat/kanavat/{id}", axum::routing::delete(omat::poista_kanava))
        .route("/livetv/omat/kanavat/{id}/kokeile", post(omat::kokeile_kanava))
        .route("/livetv/omat/kanavat/{id}/yksityinen", axum::routing::put(omat::aseta_yksityinen))
        // beta.35: kanavakohtainen ohjelmaopas (iptv-org-hakija media-epg-kontissa)
        .route("/livetv/omat/opas/haku", get(omat_opas::haku))
        .route("/livetv/omat/kanavat/{id}/opas", get(omat_opas::kanavan_opas).put(omat_opas::aseta).delete(omat_opas::poista))
        // beta.37: oman kanavan jako kaikille (omistaja ehdottaa, ylläpitäjä hyväksyy)
        .route("/livetv/omat/kanavat/{id}/jako", axum::routing::put(omat_jako::aseta))
        .route("/admin/kanavalahteet/jaot/{id}/hyvaksy", post(omat_jako::admin_hyvaksy))
        .route("/admin/kanavalahteet/jaot/{id}/hylkaa", post(omat_jako::admin_hylkaa))
        .route("/livetv/omat/yksityisyys/pin", post(omat::aseta_pin))
        .route("/livetv/omat/yksityisyys/pin/poista", post(omat::poista_pin))
        .route("/livetv/omat/yksityisyys/avaa", post(omat::avaa))
        .route("/livetv/omat/yksityisyys/lukitse", post(omat::lukitse))
        // 0.8.0: valmiin reunan suojauskortti (vain luku).
        .route("/admin/reuna", get(reuna::tila))
        .route("/admin/kanavalahteet", get(omat::admin_lista))
        .route("/admin/kanavalahteet/{palvelin}/hyvaksy", post(omat::admin_hyvaksy))
        .route("/admin/kanavalahteet/{palvelin}/hylkaa", post(omat::admin_hylkaa))
        .route("/cast/devices", get(cast::devices))
        .route("/cast/{device}", get(cast::status))
        .route("/cast/{device}/play", post(cast::play))
        .route("/cast/{device}/control", post(cast::control))
        .route("/ratings", get(admin::ratings))
        .route("/admin/status", get(admin::status))
        // 0.18.0: päivitysten tarkistus vain pyynnöstä (ei taustahakua, ei itsepäivitystä).
        .route("/admin/paivitykset", get(paivitykset::admin_paivitykset))
        .route("/admin/loki", get(loki::admin_loki))
        .route("/admin/scan", post(admin::scan))
        .route("/yksityinen", get(yksityinen::tila))
        .route("/yksityinen/avaa", post(yksityinen::avaa))
        .route("/yksityinen/lukitse", post(yksityinen::lukitse))
        .route("/yksityinen/pin", post(yksityinen::aseta_pin))
        .route("/admin/kirjastot", get(kirjastot::lista).post(kirjastot::luo))
        .route("/admin/kirjastot/kansiot", get(kirjastot::kansiot))
        .route("/admin/kirjastot/{id}", axum::routing::put(kirjastot::muuta).delete(kirjastot::poista))
        .route("/admin/kirjastot/{id}/nakyvyys", axum::routing::put(kirjastot::aseta_nakyvyys))
        .route("/admin/livetv", get(asetukset::admin_livetv))
        .route("/admin/livetv/opas", post(asetukset::admin_opas))
        .route("/admin/tehtavat", get(asetukset::admin_tehtavat))
        .route("/admin/esikatselukuvat/kaynnista", post(trickplay::admin_kaynnista))
        .route("/admin/esikatselukuvat/pysayta", post(trickplay::admin_pysayta))
        .route("/admin/liitannaiset", get(asetukset::admin_liitannaiset))
        .route("/admin/linkkikortit", get(linkkikortit::lista).post(linkkikortit::lisaa))
        .route("/admin/linkkikortit/jarjestys", axum::routing::put(linkkikortit::jarjesta))
        .route("/admin/linkkikortit/{id}", axum::routing::put(linkkikortit::muuta).delete(linkkikortit::poista))
        .route("/admin/ulkoasut", get(ulkoasut::admin_lista).post(ulkoasut::asenna).layer(DefaultBodyLimit::max(ulkoasut::MAX_PYYNTO)))
        .route("/admin/ulkoasut/pakotus", axum::routing::put(ulkoasut::aseta_pakotus))
        .route("/admin/tekoaly", get(tekoaly::admin_tila).put(tekoaly::admin_aseta))
        .route("/admin/tekoaly/rakenna", post(tekoaly::admin_rakenna))
        .route("/haku/merkitys", get(tekoaly::hae))
        .route("/me/tekoaly", axum::routing::put(tekoaly::aseta_profiili))
        .route("/me/kielimalli", axum::routing::put(kielimalli::aseta_profiili))
        .route("/tekoaly/lisatieto", post(kielimalli::lisatieto))
        .route("/tekoaly/vinkit", post(kielimalli::vinkit))
        .route("/admin/kielimalli", get(kielimalli::admin_lue).put(kielimalli::admin_aseta).delete(kielimalli::admin_poista))
        .route("/admin/kielimalli/testi", post(kielimalli::admin_testi))
        // 0.42.0: tekoälyavustajan kytkentä (MCP).
        .route("/admin/avustaja", get(avustaja::admin_lue).put(avustaja::admin_aseta))
        .route("/admin/avustaja/tunnisteet", post(avustaja::admin_luo))
        .route("/admin/avustaja/tunnisteet/{id}", axum::routing::delete(avustaja::admin_mitatoi))
        .route("/admin/ulkoasut/{id}", axum::routing::delete(ulkoasut::poista))
        .route("/admin/jarjestelma", get(jarjestelma::hae))
        .route("/admin/jarjestelma/uudelleenkaynnistys", post(jarjestelma::uudelleenkaynnistys))
        .route("/admin/jarjestelma/{ryhma}", axum::routing::put(jarjestelma::tallenna).delete(jarjestelma::poista_kasittelija))
        .route("/admin/jarjestelma/{ryhma}/testaa", post(jarjestelma::testaa_kasittelija))
        .route("/admin/jellyfin-avaimet", get(asetukset::admin_jellyfin_avaimet).post(asetukset::admin_luo_jellyfin_avain))
        .route("/admin/jellyfin-avaimet/{app}", axum::routing::delete(asetukset::admin_poista_jellyfin_avain))
        // Laitteet (beta.10): pariliitos televisiolle ja laitelista.
        .route("/laite/komennot", get(etatoisto::poll).delete(etatoisto::leave))
        // 1.3: puhelimen taustakysely (ei pidä istuntoa auki eikä näy Live-tilanteessa)
        .route("/laite/uutuudet", get(uutuudet::kysy))
        // 0.23.0: puhelinsovelluksen WebView saa selainistunnon laitteen istunnosta (kertakoodi).
        .route("/laite/verkkoistunto", post(verkkosiirto::luo))
        // beta.55: television vastaus lupakyselyyn.
        .route("/laite/lupa", post(etatoisto::lupa_vastaus))
        // beta.25: TV-sovelluksen automaattinen päivitys (V3).
        .route("/laite/paivitys", get(tvpaivitys::tarkista))
        .route("/laite/paivitys/apk", get(tvpaivitys::lataa))
        // beta.60: puhelinsovelluksen ensiasennus selaimesta.
        .route("/me/mobiilisovellus", get(tvpaivitys::me_mobiili))
        .route("/me/mobiilisovellus/apk", get(tvpaivitys::me_mobiili_apk))
        .route("/admin/tv", get(tvpaivitys::admin_tila))
        .route("/admin/tv/julkaise", post(tvpaivitys::admin_julkaise))
        .route("/admin/tv/pysayta", post(tvpaivitys::admin_pysayta))
        .route("/admin/tv/testilaite", post(tvpaivitys::admin_testilaite))
        .route("/laite/pariliitos", post(laite::start))
        .route("/laite/pariliitos/tila", post(laite::poll))
        .route("/laite/pariliitos/{koodi}", get(laite::lookup))
        .route("/laite/hyvaksy", post(laite::decide))
        .route("/laitteet", get(laite::list).delete(laite::delete_all))
        .route("/laitteet/{id}", axum::routing::delete(laite::delete_one))
        // beta.52: kioskitila (oma televisio) ja pääkäyttäjän Liitetyt laitteet (toimii kaikkialta, muutokset tuoreella kirjautumisella).
        .route("/laitteet/{id}/kioski", post(kioski::aseta_oma))
        // beta.55: oman television "Salli aina" -lupien peruminen.
        .route("/laitteet/{id}/luvat/{tili}", axum::routing::delete(laite::peru_lupa))
        .route("/liitetyt", get(kioski::admin_lista))
        .route("/liitetyt/{id}", axum::routing::delete(kioski::admin_poista))
        .route("/liitetyt/{id}/kioski", post(kioski::admin_aseta))
        // Vikailmoitukset (beta.12): kuka tahansa kirjautunut ilmoittaa, ylläpitäjä käsittelee.
        .route("/ilmoitukset", post(ilmoitus::create))
        .route("/admin/ilmoitukset", get(ilmoitus::list))
        .route("/admin/ilmoitukset/{id}", axum::routing::patch(ilmoitus::update))
        .route("/admin/ilmoitukset/{id}/kehittajille", get(ilmoitus::kehittajille).post(ilmoitus::merkitse_valitetyksi));

    Router::new()
        .route("/healthz", get(healthz))
        .route("/.well-known/assetlinks.json", get(assetlinks))
        .route("/readyz", get(readyz))
        // 0.42.0: tekoälyavustaja (MCP): oletuksena pois, oma tunniste, vain luku.
        .route("/mcp", post(avustaja::mcp))
        .route("/auth/login", get(auth::login))
        .route("/auth/laite-siirto", get(verkkosiirto::avaa))
        .route("/auth/callback", get(auth::callback))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/backchannel-logout", post(auth::backchannel_logout))
        .route("/img/{id}/{kind}", get(images::image))
        .route("/pelikuva/{id}", get(pelit::kansikuva))
        .route("/ulkoasut/{id}/{tiedosto}", get(ulkoasut::tiedosto))
        // 1.11.0: Jellyfinin tallennusviritin (vain Jellyfin-kontista; ks. omat_tallennus).
        .route("/sisainen/tallennus/kanavat.m3u", get(omat_tallennus::kanavat_m3u))
        .route("/sisainen/tallennus/{id}/index.m3u8", get(omat_tallennus::kanava))
        .route("/stream/{token}/{*rest}", get(stream::proxy).head(stream::proxy).options(stream::preflight))
        // 0.35.1: isot JSON-vastaukset gzip-pakattuina (pakkaus.rs: vain sallitut sisältöreitit).
        .nest("/api", api.layer(middleware::from_fn(pakkaus::merkitse)).layer(pakkaus::kerros()))
        .fallback(web::spa)
        .layer(DefaultBodyLimit::max(256 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), web::security_headers))
        .layer(middleware::from_fn_with_state(state.clone(), jarjestelma::kytkimet))
        // beta.43.2 (T4): X-Real-Ip vain Traefikiltä; ajetaan ennen reitittimiä (uloin kerros lokia lukuun ottamatta).
        .layer(middleware::from_fn_with_state(state.clone(), proxy::sanitize))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|req: &Request| {
                    tracing::info_span!("pyyntö", metodi = %req.method(), polku = %redacted_path(req.uri().path()))
                })
                .on_request(())
                .on_response(|res: &axum::response::Response, latency: Duration, _span: &Span| {
                    tracing::info!(tila = res.status().as_u16(), kesto_ms = latency.as_millis() as u64, "vastaus");
                }),
        )
        .with_state(state)
}

/// Android App Links (media beta.57): television QR-koodi (`/liita?koodi=…`) avaa puhelinsovelluksen suoraan,
/// kun puhelimessa on sovellus; muuten selain avaa hyväksyntäsivun. Jokainen asentaja allekirjoittaa sovelluksen
/// omalla avaimellaan, joten sormenjälki annetaan asetuksena: `DEPLEX_ANDROID_CERT_SHA256` (pilkuilla erotettuna,
/// muoto `AB:CD:…`) ja tarvittaessa `DEPLEX_ANDROID_APP_ID` (oletus `io.github.nrahkko.deplex.mobile`).
/// Ilman sormenjälkeä vastaus on 404, eikä Android ohjaa linkkejä sovellukseen.
async fn assetlinks() -> axum::response::Response {
    use axum::response::IntoResponse;
    let sormenjaljet: Vec<String> = config::env("DEPLEX_ANDROID_CERT_SHA256")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| s.len() == 95 && s.split(':').all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit())))
        .collect();
    if sormenjaljet.is_empty() {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    }
    let paketti = config::env("DEPLEX_ANDROID_APP_ID")
        .filter(|p| p.len() <= 150 && p.split('.').count() >= 2 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_'))
        .unwrap_or_else(|| "io.github.nrahkko.deplex.mobile".to_string());
    (
        [(axum::http::header::CACHE_CONTROL, "public, max-age=3600")],
        axum::Json(serde_json::json!([{
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": {
                "namespace": "android_app",
                "package_name": paketti,
                "sha256_cert_fingerprints": sormenjaljet,
            }
        }])),
    )
        .into_response()
}

async fn jellyfin_supervisor(state: AppState) {
    let mut delay = Duration::from_secs(2);
    loop {
        let extra = setup::stored_libraries(&state).await;
        match state.jf.bootstrap(&state.cfg, &extra).await {
            Ok(()) => {
                let version = state.jf.status().await.version.unwrap_or_else(|| "?".into());
                tracing::info!(versio = %version, "Jellyfin valmiina");
                // Yhdistetyt kirjastot profiileille, sitten uuden version rajaukset (esim.
                // suora TV) myös vanhoille profiileille.
                profiles::apply_library_moves(&state).await;
                profiles::sync_policies(&state).await;
                let s = state.clone();
                tokio::spawn(async move { s.jf.verify_scan().await });
                break;
            }
            Err(e) => {
                tracing::warn!(virhe = %e, odotus_s = delay.as_secs(), "Jellyfinin alustus ei onnistunut vielä");
                state.jf.mark_unavailable(e.to_string()).await;
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(60));
            }
        }
    }
    // Valmiuden seuranta: tila näkyy käyttöliittymälle (/api/me → engine).
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        match state.jf.public_info().await {
            Ok(_) => {
                let st = state.jf.status().await;
                if !st.ready {
                    let extra = setup::stored_libraries(&state).await;
                    match state.jf.bootstrap(&state.cfg, &extra).await {
                        Ok(()) => {
                            profiles::apply_library_moves(&state).await;
                            profiles::sync_policies(&state).await;
                        }
                        Err(e) => state.jf.mark_unavailable(e.to_string()).await,
                    }
                }
            }
            Err(e) => state.jf.mark_unavailable(e.to_string()).await,
        }
    }
}

async fn session_janitor(state: AppState) {
    loop {
        tokio::time::sleep(Duration::from_secs(3600)).await;
        match db::prune_pairings(&state.db).await {
            Ok(n) if n > 0 => tracing::info!(pariliitoksia = n, "vanhat pariliitokset poistettu"),
            Ok(_) => {}
            Err(e) => tracing::warn!(virhe = %e, "pariliitosten siivous epäonnistui"),
        }
        match kioski::siivoa_vieraat(&state.db, state.cfg.kioski_vieras_idle).await {
            Ok(ended) => {
                if !ended.is_empty() {
                    tracing::info!(istuntoja = ended.len(), "kioskitelevisioiden vierasistunnot päätetty tyhjäkäynnin jälkeen");
                }
                for s in ended {
                    state.cache.invalidate(s.id);
                    auth::session::revoke_jf_token(&state, s.id, s.jf_token, s.jf_device_id);
                }
            }
            Err(e) => tracing::warn!(virhe = %e, "vierasistuntojen siivous epäonnistui"),
        }
        match db::prune_sessions(&state.db, state.cfg.session_idle, state.cfg.device_idle).await {
            Ok(ended) => {
                if !ended.is_empty() {
                    tracing::info!(istuntoja = ended.len(), "vanhentuneet istunnot poistettu");
                }
                for s in ended {
                    state.cache.invalidate(s.id);
                    auth::session::revoke_jf_token(&state, s.id, s.jf_token, s.jf_device_id);
                }
            }
            Err(e) => tracing::warn!(virhe = %e, "istuntojen siivous epäonnistui"),
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("sammutetaan");
}

async fn connect_db(cfg: &Config) -> anyhow::Result<sqlx::PgPool> {
    let mut last = None;
    for attempt in 1..=30 {
        match db::connect(cfg).await {
            Ok(p) => return Ok(p),
            Err(e) => {
                tracing::warn!(yritys = attempt, virhe = %e, "tietokanta ei vielä vastaa");
                last = Some(e);
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("tietokanta ei vastaa")))
}

async fn run() -> anyhow::Result<()> {
    let mut cfg = Config::from_env()?;
    tracing::info!(asetukset = ?cfg, versio = env!("CARGO_PKG_VERSION"), "käynnistyy");
    let db = connect_db(&cfg).await?;
    // Deplex 0.3: ylläpidon asetukset kannasta (ympäristö voittaa).
    let (osoite_kannasta, ominaisuudet) = jarjestelma::kaynnistys(&mut cfg, &db).await;
    // 0.8.0: esimerkkikanavan rivi voi tulla myös ympäristömuuttujasta (DEPLEX_LIVETV_TUNERS).
    esimerkki::valmistele(&mut cfg.livetv);
    let cfg_tv_jakelu = cfg.tv_jakelu.clone();
    let osoitepalvelu = osoite::Osoitepalvelu::new(cfg.osoitepalvelu.as_ref().map(|u| u.to_string()), cfg.osoite_avain.as_deref())?;
    // CSP: selain saa kysyä osoitteensa osoitepalvelulta (vain sen alkuperä).
    let connect_extra: Vec<String> = cfg.osoitepalvelu.as_ref().map(|u| u.origin().ascii_serialization()).into_iter().collect();
    let state = AppState::new(Inner {
        keys: Keys::derive(&cfg.session_key),
        // OIDC rakennetaan tilan luonnin jälkeen, kun osoite (ympäristö tai kanta) tunnetaan.
        oidc: state::Live::new(None),
        jf: Jellyfin::new(&cfg)?,
        modules: Modules::new(cfg.modules.clone())?,
        web: WebAssets::load(&cfg.static_dir, &connect_extra),
        cache: SessionCache::default(),
        pair_guard: laite::PairGuard::default(),
        login_guard: local::LoginGuard::default(),
        setup: setup::SetupState::default(),
        cast: cast::CastManager::new(&cfg.cast_devices),
        etatoisto: etatoisto::Etatoisto::default(),
        esimerkki_opas: esimerkki::Opas::new(esimerkki::kaytossa(&cfg.livetv)),
        tallenne_ajo: tokio::sync::Mutex::new(()),
        mobiili_jakelu: tvpaivitys::Jakelu::lajille(tvpaivitys::Laji::Mobiili, cfg_tv_jakelu.clone()),
        tv_jakelu: tvpaivitys::Jakelu::new(cfg_tv_jakelu),
        osoite: osoitepalvelu,
        ext_http: {
            // Uudelleenohjaus vain sallitulle palvelimelle: läpivienti ei saa päätyä
            // lähiverkon osoitteeseen, vaikka lähde ohjaisi sinne.
            let hosts = cfg.livetv.passthrough_hosts.clone();
            let dev = cfg.dev_mode;
            reqwest::Client::builder()
                .no_proxy()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(30))
                .user_agent(concat!("deplex/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::custom(move |a| {
                    if a.previous().len() >= 3 || !livetv::passthrough_allowed(&hosts, dev, a.url()) {
                        a.stop()
                    } else {
                        a.follow()
                    }
                }))
                .build()?
        },
        omat: omat::Omat::new(&cfg)?,
        omat_opas: cfg.livetv.omat_opas.as_ref().map(omat_opas::Opas::new).transpose()?,
        versions: versiot::Versions::default(),
        seerr: state::Live::new(cfg.seerr.as_ref().map(seerr::Seerr::new).transpose()?),
        romm: state::Live::new(cfg.romm.as_ref().map(pelit::Romm::new).transpose()?),
        sonarr: cfg.sonarr.as_ref().map(puuttuvat::Sonarr::new).transpose()?,
        immich: state::Live::new(cfg.immich.as_ref().map(kuvat::Immich::new).transpose()?),
        radio: cfg.radio.as_ref().map(radio::Radio::new).transpose()?,
        matrix: cfg.matrix.as_ref().map(matrix::Matrix::new).transpose()?,
        tekstitys: state::Live::new(cfg.subtitles.as_ref().map(tekstitys::Tekstitys::new).transpose()?),
        proxy: proxy::ProxyTrust::new(cfg.proxy_host.clone()),
        omat_tallennus: omat_tallennus::Tallennus::new(&cfg),
        alkuteema: alkuteema::Muisti::default(),
        kioski: kioski::Virittimet::default(),
        virittimet: virittimet::Avoimet::default(),
        nakymat: nakyma::Muisti::default(),
        julkinen: std::sync::RwLock::new(osoite_kannasta),
        ominaisuudet: std::sync::RwLock::new(ominaisuudet),
        restart_needed: std::sync::atomic::AtomicBool::new(false),
        live: live::Live::default(),
        db,
        cfg,
    });
    jarjestelma::ota_kayttoon(&state).await;
    ulkoasut::lataa(&state).await;
    tekoaly::kaynnista(state.clone()).await;
    setup::init(&state).await;
    tokio::spawn(jellyfin_supervisor(state.clone()));
    tokio::spawn(session_janitor(state.clone()));
    {
        let s = state.clone();
        tokio::spawn(async move { s.modules.run().await });
    }
    tokio::spawn(cast::CastManager::run(state.clone()));
    tokio::spawn(etatoisto::run(state.clone()));
    tokio::spawn(virittimet::run(state.clone()));
    // 1.10: Kuvat — kerran käynnistyessä: tavoittaako ydin Immichin (lokiin; ei avainta, julkinen ping).
    {
        let s = state.clone();
        tokio::spawn(async move {
            if let Some(im) = s.immich.get() {
                im.tarkista().await;
            }
        });
    }
    tokio::spawn(tvpaivitys::run(state.clone()));
    tokio::spawn(osoite::run(state.clone()));
    tokio::spawn(versiot::run(state.clone()));
    tokio::spawn(toiveet::run(state.clone()));
    tokio::spawn(radio::run(state.clone()));
    tokio::spawn(tallenne::run(state.clone()));
    tokio::spawn(tallenne::ensimmainen(state.clone()));
    tokio::spawn(matkaversio::run(state.clone()));
    tokio::spawn(tunnistus::run(state.clone()));
    tokio::spawn(kokoelmat::run(state.clone()));
    tokio::spawn(uutuudet::run(state.clone()));
    tokio::spawn(suositukset::run(state.clone()));
    tokio::spawn(tekstitys::run(state.clone()));
    tokio::spawn(matrix::check(state.clone()));
    if state.cfg.livetv.enabled() && state.cfg.livetv.omat {
        tokio::spawn(omat::run(state.clone()));
        tokio::spawn(omat_opas::run(state.clone()));
        tokio::spawn(omat_tallennus::run(state.clone()));
        tokio::spawn(omat_sarjat::run(state.clone()));
    }
    tilastot::start(state.clone());
    tokio::spawn(tilastot::run(state.clone()));
    tokio::spawn(live::run(state.clone()));
    let listener = tokio::net::TcpListener::bind(state.cfg.listen).await?;
    tracing::info!(osoite = %state.cfg.listen, "kuunnellaan");
    axum::serve(listener, router(state).into_make_service_with_connect_info::<std::net::SocketAddr>())
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

/// `deplex reset-link <tunnus>`: salasanan palautuslinkki ilman kirjautumista. Ajetaan palvelimella
/// (`docker exec deplex /deplex reset-link aino`), joten se vaatii pääsyn konttiin eikä avaa mitään verkkoon.
async fn palautuslinkki_komento(tunnus: Option<String>) -> anyhow::Result<()> {
    let tunnus = tunnus.filter(|t| !t.trim().is_empty()).ok_or_else(|| anyhow::anyhow!("Käyttö: deplex reset-link <käyttäjätunnus tai sähköposti>"))?;
    let mut cfg = Config::from_env()?;
    let db = connect_db(&cfg).await?;
    let (osoite_kannasta, _) = jarjestelma::kaynnistys(&mut cfg, &db).await;
    let login = db::local_login_by_identifier(&db, tunnus.trim())
        .await?
        .ok_or_else(|| anyhow::anyhow!("Paikallista tiliä ei löytynyt: {tunnus}"))?;
    let vanhenee = time::OffsetDateTime::now_utc() + time::Duration::hours(palautus::VOIMASSA_TUNTEJA);
    let tunniste = palautus::luo_tunniste(&Keys::derive(&cfg.session_key), &login, vanhenee)
        .ok_or_else(|| anyhow::anyhow!("Tili kirjautuu kertakirjautumispalvelimen kautta; salasana vaihdetaan siellä."))?;
    let alku = if cfg.public_url_env { cfg.public_origin() } else { osoite_kannasta.map(|u| u.origin().ascii_serialization()).unwrap_or_else(|| cfg.public_origin()) };
    db::audit(&db, Some(login.account.id), None, "password_reset_link", serde_json::json!({ "account": login.account.id, "cli": true })).await;
    println!("{alku}/palauta/{tunniste}");
    println!("Voimassa {} tuntia, toimii kerran. Linkki asettaa uuden salasanan ja poistaa kaksivaiheisen tunnistuksen.", palautus::VOIMASSA_TUNTEJA);
    Ok(())
}

/// `deplex backup [tiedosto]`: varmuuskopio tiedostoon tai (ilman nimeä tai nimellä `-`) vakiotulosteeseen,
/// esim. `docker exec deplex /deplex backup > deplex-backup.tar.gz`. Ei muuta kantaa.
async fn varmuuskopio_komento(kohde: Option<String>) -> anyhow::Result<()> {
    use std::io::Write;
    let cfg = Config::from_env()?;
    let db = db::connect_raaka(&cfg).await?;
    let (tiedot, tavut) = varmuuskopio::luo(&db, &cfg.data_dir).await?;
    let rivit: u64 = tiedot.taulut.iter().map(|t| t.rivit).sum();
    match kohde.as_deref().filter(|k| *k != "-") {
        Some(polku) => std::fs::write(polku, &tavut).map_err(|e| anyhow::anyhow!("{polku}: {e}"))?,
        None => std::io::stdout().write_all(&tavut)?,
    }
    eprintln!("Varmuuskopio: {} taulua, {rivit} riviä, {} tiedostoa, {} tavua. Säilytä se kuin salasana: mukana ovat palvelimen avaimet.", tiedot.taulut.len(), tiedot.tiedostot.len(), tavut.len());
    Ok(())
}

/// `deplex restore-backup <tiedosto tai -> --yes`: palauttaa varmuuskopion. Tyhjentää nykyisen kannan,
/// joten vaatii `--yes`; ilman sitä kertoo vain, mitä kopiossa on. Lopuksi ydin käynnistetään uudelleen.
async fn palautus_komento(args: Vec<String>) -> anyhow::Result<()> {
    use std::io::Read;
    let vahvistettu = args.iter().any(|a| a == "--yes");
    let lahde = args.iter().find(|a| !a.starts_with("--")).ok_or_else(|| anyhow::anyhow!("Käyttö: deplex restore-backup <tiedosto tai -> --yes"))?;
    let mut tavut = Vec::new();
    if lahde == "-" {
        std::io::stdin().read_to_end(&mut tavut)?;
    } else {
        tavut = std::fs::read(lahde).map_err(|e| anyhow::anyhow!("{lahde}: {e}"))?;
    }
    let purettu = varmuuskopio::pura(&tavut)?;
    let t = &purettu.tiedot;
    let rivit: u64 = t.taulut.iter().map(|x| x.rivit).sum();
    println!("Varmuuskopio: Deplex {}, luotu {}, {} taulua, {rivit} riviä, {} tiedostoa.", t.versio, t.luotu, t.taulut.len(), t.tiedostot.len());
    if !vahvistettu {
        println!("Palautus korvaa tämän palvelimen tilit, profiilit, asetukset ja avaimet. Lisää --yes, kun haluat palauttaa.");
        return Ok(());
    }
    let cfg = Config::from_env()?;
    let db = db::connect_raaka(&cfg).await?;
    let ladattu = varmuuskopio::palauta(&db, &cfg.data_dir, &purettu).await?;
    println!("Palautettu: {ladattu} riviä. Käynnistä Deplex uudelleen (docker restart deplex), jotta avaimet ja asetukset tulevat käyttöön.");
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        return healthcheck();
    }
    // 0.33.0: `deplex reset-link <käyttäjätunnus tai sähköposti>` tulostaa salasanan palautuslinkin (ainoa ylläpitäjä lukossa).
    if std::env::args().nth(1).as_deref() == Some("reset-link") {
        return match palautuslinkki_komento(std::env::args().nth(2)).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    // 0.33.0: `deplex backup [tiedosto]` ja `deplex restore-backup <tiedosto> --yes`.
    let komento = std::env::args().nth(1);
    if matches!(komento.as_deref(), Some("backup") | Some("restore-backup")) {
        let tulos = if komento.as_deref() == Some("backup") { varmuuskopio_komento(std::env::args().nth(2)).await } else { palautus_komento(std::env::args().skip(2).collect()).await };
        return match tulos {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e:#}");
                ExitCode::FAILURE
            }
        };
    }
    let _loki = init_tracing();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(virhe = ?e, "pysähtyi virheeseen");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn striimin_polku_sensuroidaan_lokista() {
        assert_eq!(super::redacted_path("/stream/v1.abc.def/videos/x/main.m3u8"), "/stream/…/videos/x/main.m3u8");
        assert_eq!(super::redacted_path("/api/me"), "/api/me");
        assert_eq!(super::redacted_path("/api/laite/pariliitos/ABCD-EFGH"), "/api/laite/pariliitos/…");
        assert_eq!(super::redacted_path("/api/laite/pariliitos"), "/api/laite/pariliitos");
    }
}
