use axum_extra::extract::cookie::{Cookie, SameSite};
use secrecy::{ExposeSecret, SecretString};

pub(crate) const ADMIN_SESSION_COOKIE: &str = "__Host-admin_session";

pub fn admin_session_cookie(token: SecretString) -> Cookie<'static> {
  Cookie::build((ADMIN_SESSION_COOKIE, token.expose_secret().to_string()))
    .http_only(true)
    .secure(true)
    .same_site(SameSite::Lax)
    .path("/")
    .build()
}

pub fn reset_admin_session_cookie() -> Cookie<'static> {
  Cookie::build((ADMIN_SESSION_COOKIE, ""))
    .http_only(true)
    .secure(true)
    .same_site(SameSite::Lax)
    .path("/")
    .removal()
    .build()
}
