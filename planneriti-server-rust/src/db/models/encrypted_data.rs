use chrono::NaiveDateTime;

#[derive(Debug, sqlx::FromRow)]
pub struct EncryptedDataRow {
  pub id: i64,
  pub user_id: i64,
  pub data_label: String,
  pub encrypted_data: String,
  pub encryption_nonce: String,
  pub encryption_salt: String,
  pub created_at: NaiveDateTime,
}

#[derive(Debug, sqlx::FromRow)]

pub struct EncryptedDataLabelAndData {
  pub id: i64,
  pub data_label: String,
  pub created_at: NaiveDateTime,
}
