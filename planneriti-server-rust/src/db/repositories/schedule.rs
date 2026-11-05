use chrono::NaiveDate;

use crate::db::{
  Database, DatabaseResult,
  models::schedule::{DateOverridePeriodsRow, DateOverrideRemovedPeriodsRow, DateOverrideRow},
};

pub trait DateOverrideRepository {
  async fn list_date_overrides(db: &Database) -> DatabaseResult<Vec<DateOverrideRow>>;

  async fn list_period_overrides_by_date_override_id(
    db: &Database,
    override_id: u64,
  ) -> DatabaseResult<Vec<DateOverridePeriodsRow>>;

  async fn list_period_removals_by_date_override_id(
    db: &Database,
    override_id: u64,
  ) -> DatabaseResult<Vec<DateOverrideRemovedPeriodsRow>>;

  async fn find_date_override(
    db: &Database,
    date: NaiveDate,
    group_id: Option<&str>,
  ) -> DatabaseResult<Option<DateOverrideRow>>;

  async fn list_date_overrides_for_period_paged(
    db: &Database,
    start_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
  );
}
