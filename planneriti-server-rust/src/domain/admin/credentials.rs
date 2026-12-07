use secrecy::SecretString;

pub struct AdminCredentials {
  pub username: String,
  pub password: SecretString,
}
