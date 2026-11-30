use std::sync::Arc;

use axum::{Extension, Json, extract::State};
use reqwest::StatusCode;
use secrecy::ExposeSecret;

use crate::{
  config::Config,
  domain::admin::{credentials::AdminCredentials, session::AdminSession},
  error::{AppError, AppResponse, AppResult},
  http::{
    cookies::{admin_session_cookie, reset_admin_session_cookie},
    dto::admin::{GetSessionResponse, LoginPayload, LoginResponse},
  },
  services::admin::AdminAuthService,
};

pub async fn get_session(
  Extension(session): Extension<AdminSession>,
  State(config): State<Arc<Config>>,
) -> AppResult<Json<GetSessionResponse>> {
  let expires_at = session.created_at + config.admin.session.max_lifetime;

  Ok(AppResponse::new(
    StatusCode::OK,
    Json(GetSessionResponse {
      username: session.username,
      authenticated: true,
      expires_at,
    }),
  ))
}

pub async fn logout(
  Extension(session): Extension<AdminSession>,
  State(admin): State<Arc<AdminAuthService>>,
) -> AppResult<()> {
  admin.logout(&session.token_hash).await?;

  let response =
    AppResponse::empty(StatusCode::NO_CONTENT).with_cookie(reset_admin_session_cookie())?;

  Ok(response)
}

/// Username is compared in constant time by the verifier, so no length-based
/// timing leak. A cap bounds memory and keeps verification cheap.
const MAX_USERNAME_LEN: usize = 64;
/// Argon2 can hash arbitrarily long passwords, but hashing multi-megabyte
/// inputs on every login is a denial-of-service vector. Cap at 128 bytes.
const MAX_PASSWORD_LEN: usize = 128;

pub async fn login(
  State(admin): State<Arc<AdminAuthService>>,
  Json(payload): Json<LoginPayload>,
) -> AppResult<Json<LoginResponse>> {
  let password = payload.password.expose_secret();
  let username = payload.username.trim().to_owned();

  if username.is_empty()
    || password.is_empty()
    || username.len() > MAX_USERNAME_LEN
    || password.len() > MAX_PASSWORD_LEN
  {
    return Err(AppError::BadRequest {
      message: "Expected a valid username and password".to_string(),
    });
  }

  let credentials = AdminCredentials {
    username,
    password: payload.password,
  };

  let session = admin.login(credentials).await?;

  let response = AppResponse::new(
    StatusCode::OK,
    Json(LoginResponse {
      username: session.session.username,
      authenticated: true,
    }),
  )
  .with_cookie(admin_session_cookie(session.token))?;

  Ok(response)
}
