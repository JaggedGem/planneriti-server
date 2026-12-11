#[derive(Debug, sqlx::FromRow)]
pub struct ConsensusPolicyRow {
  pub id: i64,
  pub min_duration_micros: i64,
  pub max_duration_micros: i64,
  pub min_contributors: i64,
  pub min_winning_votes: i64,
  pub min_established_supporters: i64,
  pub min_agreement_bps: i16,
}
