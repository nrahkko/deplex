//! Profiilin rajaukset Jellyfinin käyttäjäpolitiikaksi.

use serde_json::{Value, json};

use super::RatingLevel;
use crate::{db::Profile, kirjastot::Nakyvyys};

/// Luokittelemattomat sisältötyypit, jotka piilotetaan lapsiprofiileilta.
///
/// Musiikki ei ole listalla: levyillä ei juuri koskaan ole ikärajaa, ja
/// musiikki kuuluu kaikille profiileille (päätös 19.10.2026). Näkyvyyttä
/// rajaa yhä se, onko musiikkikirjasto valittu profiilin kirjastoihin.
const UNRATED_FOR_CHILDREN: [&str; 8] = [
    "Movie",
    "Trailer",
    "Series",
    "Book",
    "LiveTvChannel",
    "LiveTvProgram",
    "ChannelContent",
    "Other",
];

#[derive(Debug, Clone)]
pub struct PolicySpec {
    pub child: bool,
    pub max_rating: Option<(i64, Option<i64>)>,
    /// None = kaikki kirjastot (`EnableAllFolders`); muuten vain nämä (0.9.0: `Nakyvyys::kansiot`).
    pub folders: Option<Vec<String>>,
    /// Suora TV (kanavat, opas, suora toisto).
    pub live_tv: bool,
    /// Tallennusten ajastus ja poisto.
    pub live_tv_manage: bool,
}

impl PolicySpec {
    pub fn from_profile(p: &Profile, ratings: &[RatingLevel], nakyvyys: &Nakyvyys) -> Self {
        let max_rating = p.max_rating.as_deref().map(|lvl| {
            ratings
                .iter()
                .find(|r| r.level == lvl)
                .map(|r| (r.score, r.sub_score))
                .unwrap_or_else(|| (if lvl == "S" { 0 } else { lvl.parse().unwrap_or(0) }, None))
        });
        Self {
            child: p.kind == "child",
            max_rating,
            folders: nakyvyys.kansiot(p),
            live_tv: p.live_tv_allowed(),
            live_tv_manage: p.live_tv_manage(),
        }
    }

    /// Kirjoittaa rajaukset olemassa olevan politiikan päälle. Muut kentät säilyvät.
    pub fn apply(&self, p: &mut Value) {
        // Kaikille: ei ylläpitoa, ei poistoja, ei jakoa, ei kauko-ohjausta.
        p["IsAdministrator"] = json!(false);
        p["IsHidden"] = json!(true);
        p["IsDisabled"] = json!(false);
        p["EnableRemoteAccess"] = json!(true);
        p["EnableMediaPlayback"] = json!(true);
        p["EnableAudioPlaybackTranscoding"] = json!(true);
        p["EnableVideoPlaybackTranscoding"] = json!(true);
        p["EnablePlaybackRemuxing"] = json!(true);
        p["EnableContentDownloading"] = json!(false);
        p["EnableContentDeletion"] = json!(false);
        p["EnableContentDeletionFromFolders"] = json!([]);
        p["EnableCollectionManagement"] = json!(false);
        p["EnableSubtitleManagement"] = json!(false);
        p["EnableLyricManagement"] = json!(false);
        p["EnableUserPreferenceAccess"] = json!(false);
        // Suora TV: Jellyfin valvoo oikeuden itsekin, ei vain käyttöliittymä (päätös 19.10.2026).
        p["EnableLiveTvAccess"] = json!(self.live_tv);
        p["EnableLiveTvManagement"] = json!(self.live_tv_manage);
        p["EnableRemoteControlOfOtherUsers"] = json!(false);
        p["EnableSharedDeviceControl"] = json!(false);
        p["EnablePublicSharing"] = json!(false);
        p["EnableSyncTranscoding"] = json!(false);
        p["EnableMediaConversion"] = json!(false);
        p["EnableAllDevices"] = json!(true);
        p["EnableAllChannels"] = json!(false);
        p["EnabledChannels"] = json!([]);
        p["SyncPlayAccess"] = json!("None");
        p["MaxActiveSessions"] = json!(0);

        match self.max_rating {
            Some((score, sub)) => {
                p["MaxParentalRating"] = json!(score);
                p["MaxParentalSubRating"] = sub.map(|s| json!(s)).unwrap_or(Value::Null);
            }
            None => {
                p["MaxParentalRating"] = Value::Null;
                p["MaxParentalSubRating"] = Value::Null;
            }
        }
        p["BlockUnratedItems"] = if self.child {
            // Suoran lähetyksen kanavilla ja ohjelmilla ei ole ikärajaa. Jos tilin omistaja on
            // sallinut lapselle suoran TV:n, niitä ei piiloteta; muu luokittelematon pysyy piilossa.
            let list: Vec<&str> = UNRATED_FOR_CHILDREN
                .iter()
                .copied()
                .filter(|t| !(self.live_tv && matches!(*t, "LiveTvChannel" | "LiveTvProgram")))
                .collect();
            json!(list)
        } else {
            json!([])
        };

        match &self.folders {
            None if !self.child => {
                p["EnableAllFolders"] = json!(true);
                p["EnabledFolders"] = json!([]);
            }
            // Lapsiprofiili ilman valittuja kirjastoja ei näe mitään: turvallinen oletus.
            None => {
                p["EnableAllFolders"] = json!(false);
                p["EnabledFolders"] = json!([]);
            }
            Some(list) => {
                p["EnableAllFolders"] = json!(false);
                p["EnabledFolders"] = json!(list);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn profile(kind: &str, rating: Option<&str>, libs: &[&str]) -> Profile {
        Profile {
            id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
            name: "Testi".into(),
            kind: kind.into(),
            avatar_color: "#fff".into(),
            pin_hash: None,
            failed_pin_attempts: 0,
            pin_locked_until: None,
            lockout_count: 0,
            max_rating: rating.map(String::from),
            allowed_libraries: libs.iter().map(|s| s.to_string()).collect(),
            theme: "yo".into(),
            subtitle_size: "m".into(),
            live_tv: None,
            jf_user_id: None,
            jf_secret: None,
        }
    }

    #[test]
    fn lapsi_rajataan() {
        let ratings = vec![RatingLevel { level: "7", score: 7, sub_score: None }];
        let spec = PolicySpec::from_profile(&profile("child", Some("7"), &["abc"]), &ratings, &Nakyvyys::default());
        let mut p = json!({ "AuthenticationProviderId": "x", "PasswordResetProviderId": "y", "IsAdministrator": true });
        spec.apply(&mut p);
        assert_eq!(p["MaxParentalRating"], 7);
        assert_eq!(p["EnableAllFolders"], false);
        assert_eq!(p["EnabledFolders"], json!(["abc"]));
        assert_eq!(p["IsAdministrator"], false);
        assert!(p["BlockUnratedItems"].as_array().unwrap().contains(&json!("Movie")));
        assert!(!p["BlockUnratedItems"].as_array().unwrap().contains(&json!("Music")), "musiikki kuuluu lapsillekin");
        // Pakolliset tuntemattomat kentät säilyvät.
        assert_eq!(p["AuthenticationProviderId"], "x");
    }

    #[test]
    fn lapsi_ilman_kirjastoja_ei_nae_mitaan() {
        let spec = PolicySpec::from_profile(&profile("child", Some("S"), &[]), &[], &Nakyvyys::default());
        let mut p = json!({});
        spec.apply(&mut p);
        assert_eq!(p["EnableAllFolders"], false);
        assert_eq!(p["EnabledFolders"], json!([]));
        assert_eq!(p["MaxParentalRating"], 0);
    }

    #[test]
    fn suora_tv_profiilityypin_mukaan() {
        // Aikuinen: oletuksena päällä, hallinta mukana.
        let spec = PolicySpec::from_profile(&profile("adult", None, &[]), &[], &Nakyvyys::default());
        let mut p = json!({});
        spec.apply(&mut p);
        assert_eq!(p["EnableLiveTvAccess"], true);
        assert_eq!(p["EnableLiveTvManagement"], true);
        // Lapsi: oletuksena pois, eikä kanavia näytetä luokittelemattomina.
        let spec = PolicySpec::from_profile(&profile("child", Some("7"), &["abc"]), &[], &Nakyvyys::default());
        let mut p = json!({});
        spec.apply(&mut p);
        assert_eq!(p["EnableLiveTvAccess"], false);
        assert_eq!(p["EnableLiveTvManagement"], false);
        assert!(p["BlockUnratedItems"].as_array().unwrap().contains(&json!("LiveTvChannel")));
        // Lapsi, jolle suora TV on sallittu: katselu kyllä, hallinta ei.
        let mut child = profile("child", Some("7"), &["abc"]);
        child.live_tv = Some(true);
        let spec = PolicySpec::from_profile(&child, &[], &Nakyvyys::default());
        let mut p = json!({});
        spec.apply(&mut p);
        assert_eq!(p["EnableLiveTvAccess"], true);
        assert_eq!(p["EnableLiveTvManagement"], false);
        let blocked = p["BlockUnratedItems"].as_array().unwrap();
        assert!(!blocked.contains(&json!("LiveTvChannel")));
        assert!(!blocked.contains(&json!("LiveTvProgram")));
        assert!(blocked.contains(&json!("Movie")), "muu luokittelematon pysyy piilossa");
        // Aikuinen, jolta suora TV on otettu pois.
        let mut adult = profile("adult", None, &[]);
        adult.live_tv = Some(false);
        let spec = PolicySpec::from_profile(&adult, &[], &Nakyvyys::default());
        let mut p = json!({});
        spec.apply(&mut p);
        assert_eq!(p["EnableLiveTvAccess"], false);
        assert_eq!(p["EnableLiveTvManagement"], false);
    }

    #[test]
    fn aikuinen_nakee_kaiken() {
        let spec = PolicySpec::from_profile(&profile("adult", None, &[]), &[], &Nakyvyys::default());
        let mut p = json!({ "MaxParentalRating": 12 });
        spec.apply(&mut p);
        assert_eq!(p["EnableAllFolders"], true);
        assert!(p["MaxParentalRating"].is_null());
        assert_eq!(p["BlockUnratedItems"], json!([]));
    }
}
