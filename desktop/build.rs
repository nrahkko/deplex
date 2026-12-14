fn main() {
    // Sovelluksen omat komennot tarvitsevat luvan (capabilities): palvelimen sivu saa vain mpv-komennot,
    // paikallinen aloitussivu vain palvelimen valinnan. 0.29.0: lataukset (palvelimen sivu ja oma Lataukset-sivu).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
        "palvelin_hae",
        "palvelin_aseta",
        "mpv_toista",
        "mpv_tila",
        "mpv_lopeta",
        "tv_asenna",
        "tv_tila",
        "tv_versio",
        "lataus_lisaa",
        "lataukset_lista",
        "lataus_pysayta",
        "lataus_poista",
        "lataus_kohta",
        "lataus_synkronoitu",
        "lataus_toista",
        "lataukset_avaa",
        "palvelin_avaa",
        "paivitys_asenna",
        "paivitys_tila",
        "upotus_toista",
        "upotus_tila",
        "upotus_ohjaa",
        "upotus_lopeta",
        "ikkuna_koko",
    ])))
    .expect("tauri build");
}
