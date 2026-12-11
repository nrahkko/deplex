fn main() {
    // Sovelluksen omat komennot tarvitsevat luvan (capabilities): palvelimen sivu saa vain mpv-komennot,
    // paikallinen aloitussivu vain palvelimen valinnan.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
        "palvelin_hae",
        "palvelin_aseta",
        "mpv_toista",
        "mpv_tila",
        "mpv_lopeta",
        "tv_asenna",
        "tv_tila",
        "tv_versio",
    ])))
    .expect("tauri build");
}
