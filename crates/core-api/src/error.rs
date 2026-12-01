//! Virheet rajapinnan vastauksiksi. Asiakas saa koodin ja lyhyen viestin;
//! sisäiset yksityiskohdat menevät vain lokiin.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use time::OffsetDateTime;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("ei istuntoa")]
    Unauthorized,
    #[error("kielletty: {0}")]
    Forbidden(&'static str),
    #[error("profiili puuttuu")]
    ProfileRequired,
    /// B15 (beta.43.6): pyyntö kuului profiilille, joka ei ole enää istunnon aktiivinen profiili.
    #[error("profiili vaihtui")]
    ProfileChanged,
    #[error("ei löytynyt")]
    NotFound,
    #[error("virheellinen pyyntö: {0}")]
    BadRequest(String),
    #[error("ristiriita: {0}")]
    Conflict(&'static str),
    #[error("PIN vaaditaan")]
    PinRequired,
    #[error("väärä PIN")]
    WrongPin { remaining: i32 },
    #[error("profiili lukittu")]
    Locked { until: OffsetDateTime },
    #[error("tuore kirjautuminen vaaditaan")]
    ReauthRequired,
    #[error("liikaa pyyntöjä: {0}")]
    TooMany(&'static str),
    #[error("moottori ei vastaa: {0}")]
    Upstream(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        AppError::Internal(anyhow::Error::new(e).context("tietokanta"))
    }
}

pub type AppResult<T> = Result<T, AppError>;

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, body) = match &self {
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, json!({"error": "no_session"})),
            AppError::Forbidden(why) => (StatusCode::FORBIDDEN, json!({"error": "forbidden", "message": why})),
            AppError::ProfileRequired => (StatusCode::CONFLICT, json!({"error": "profile_required"})),
            AppError::ProfileChanged => (StatusCode::CONFLICT, json!({"error": "profile_changed"})),
            AppError::NotFound => (StatusCode::NOT_FOUND, json!({"error": "not_found"})),
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, json!({"error": "bad_request", "message": m})),
            AppError::Conflict(m) => (StatusCode::CONFLICT, json!({"error": "conflict", "message": m})),
            AppError::PinRequired => (StatusCode::FORBIDDEN, json!({"error": "pin_required"})),
            AppError::WrongPin { remaining } => {
                (StatusCode::FORBIDDEN, json!({"error": "wrong_pin", "remaining": remaining}))
            }
            AppError::Locked { until } => (
                StatusCode::LOCKED,
                json!({"error": "locked", "until": until.format(&time::format_description::well_known::Rfc3339).ok()}),
            ),
            AppError::ReauthRequired => (StatusCode::FORBIDDEN, json!({"error": "reauth_required"})),
            AppError::TooMany(m) => (StatusCode::TOO_MANY_REQUESTS, json!({"error": "too_many", "message": m})),
            AppError::Upstream(m) => {
                tracing::warn!(virhe = %m, "moottori tai laite ei vastannut odotetusti");
                (StatusCode::BAD_GATEWAY, json!({"error": "engine_unavailable"}))
            }
            AppError::Internal(e) => {
                tracing::error!(virhe = ?e, "sisäinen virhe");
                (StatusCode::INTERNAL_SERVER_ERROR, json!({"error": "internal"}))
            }
        };
        (status, Json(body)).into_response()
    }
}
