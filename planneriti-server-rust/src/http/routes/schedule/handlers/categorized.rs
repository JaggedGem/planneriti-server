use axum::extract::{Path, Query, State};
use chrono::NaiveDate;

use crate::{
  db::{Database, repositories::schedule::DateOverrideRepository},
  error::AppResult,
};

pub struct CategoryParams {
  group_name: Option<String>,
}

pub async fn by_date(
  Path(date): Path<NaiveDate>,
  Query(params): Query<CategoryParams>,
  State(db): State<Database>,
) -> AppResult<()> {
  // todo: Change return type to Response
  let r#override = match db
    .find_date_override(date, params.group_name.as_deref())
    .await
  {
    Ok(val) => val,
    Err(error) => return Err(error.into()),
  };

  Ok(())
}
