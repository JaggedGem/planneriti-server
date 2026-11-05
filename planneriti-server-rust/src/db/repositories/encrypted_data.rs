use crate::db::{Database, DatabaseResult, models::encrypted_data::EncryptedDataRow};

pub trait EncryptedDataRepository {
  async fn get_encrypted_data_by_data_label(
    db: &Database,
    user_id: u64,
    data_label: &str,
  ) -> DatabaseResult<Option<EncryptedDataRow>>;

  async fn get_encrypted_data_by_id(
    db: &Database,
    id: u64,
  ) -> DatabaseResult<Option<EncryptedDataRow>>;

  async fn get_encrypted_data_for_user_id(
    db: &Database,
    user_id: u64,
  ) -> DatabaseResult<Vec<EncryptedDataRow>>;
}
