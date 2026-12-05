use std::sync::Arc;

use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::extract::WithRejection;
use secrecy::ExposeSecret;

use crate::{
  config::Config,
  domain::admin::{credentials::AdminCredentials, session::AdminSession},
  error::{AppError, AppResponse, AppResult},
  http::{
    cookies::{admin_session_cookie, reset_admin_session_cookie},
    dto::admin::{GetSessionResponse, LoginPayload, LoginResponse},
    extractors::AppJson,
  },
  services::admin::{
    AdminAuthService,
    credentials::{MAX_PASSWORD_BYTES, MAX_USERNAME_BYTES},
  },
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

  AppResponse::empty(StatusCode::NO_CONTENT).with_cookie(reset_admin_session_cookie())
}

pub async fn login(
  State(admin): State<Arc<AdminAuthService>>,
  WithRejection(Json(payload), _): AppJson<LoginPayload>,
) -> AppResult<Json<LoginResponse>> {
  let password = payload.password.expose_secret();
  let username = payload.username.trim();

  if username.is_empty()
    || password.is_empty()
    || username.len() > MAX_USERNAME_BYTES
    || password.len() > MAX_PASSWORD_BYTES
  {
    return Err(AppError::bad_request(
      "Expected a valid username and password",
    ));
  }

  let credentials = AdminCredentials {
    username: username.to_owned(),
    password: payload.password,
  };

  let session = admin.login(credentials).await?;

  AppResponse::new(
    StatusCode::OK,
    Json(LoginResponse {
      username: session.session.username,
      authenticated: true,
    }),
  )
  .with_cookie(admin_session_cookie(session.token))
}
