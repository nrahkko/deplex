//! `deplex-matka`: matkaversioiden tekijä (ks. lib.rs). `deplex-matka terve` = kontin terveystarkistus.
use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("terve") => deplex_matka::terve(),
        None | Some("aja") => deplex_matka::aja(),
        Some(muu) => {
            deplex_matka::loki(&format!("tuntematon komento {muu:?} (aja tai terve)"));
            ExitCode::FAILURE
        }
    }
}
