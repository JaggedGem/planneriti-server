use sqlx::{Postgres, Sqlite, Transaction};

use super::{Database, DatabaseResult};

// Keep typed SQLx transactions available to repositories without hiding SQL or
// pretending that the two engines have interchangeable query syntax.
pub enum DatabaseTransaction {
  Postgres(Transaction<'static, Postgres>),
  SQLite(Transaction<'static, Sqlite>),
}

impl Database {
  pub async fn begin(&self) -> DatabaseResult<DatabaseTransaction> {
    Ok(match self {
      Self::Postgres(pool) => DatabaseTransaction::Postgres(pool.begin().await?),
      Self::SQLite(pool) => DatabaseTransaction::SQLite(pool.begin().await?),
    })
  }
}

impl DatabaseTransaction {
  pub async fn commit(self) -> DatabaseResult<()> {
    match self {
      Self::Postgres(transaction) => transaction.commit().await?,
      Self::SQLite(transaction) => transaction.commit().await?,
    }
    Ok(())
  }

  pub async fn rollback(self) -> DatabaseResult<()> {
    match self {
      Self::Postgres(transaction) => transaction.rollback().await?,
      Self::SQLite(transaction) => transaction.rollback().await?,
    }
    Ok(())
  }
}
