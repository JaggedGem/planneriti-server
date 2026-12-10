use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::{
  quorum::contributor::{
    AttestationStatus, ContributorId, ContributorPublicKey, ContributorReputation,
  },
  schedule::date_override::{Pagination, SortDirection},
};

pub struct NewContributor {
  pub id: ContributorId,
  pub public_key: ContributorPublicKey,
  pub reputation: ContributorReputation,
  pub attestation_status: AttestationStatus,
  pub attested_at: Option<DateTime<Utc>>,
  pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct ContributorListQuery {
  pub filters: ContributorFilters,
  pub pagination: Pagination,
  pub sorting: ContributorSorting,
}

#[derive(Debug, Clone, Default)]
pub struct ContributorFilters {
  pub status: Option<ContributorStatusFilter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContributorStatusFilter {
  Active,
  Suspended,
  Blocked,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ContributorSorting {
  pub field: ContributorSortField,
  pub direction: SortDirection,
}

#[derive(Debug, Clone, Copy, Default)]
pub enum ContributorSortField {
  #[default]
  CreatedAt,
  LastSeenAt,
  Reputation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "contributor_status", rename_all = "snake_case")]
pub enum ContributorStatusRow {
  Active,
  Suspended,
  Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "attestation_status", rename_all = "snake_case")]
pub enum AttestationStatusRow {
  Verified,
  Unverified,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ContributorRow {
  pub id: Uuid,
  pub public_key: Vec<u8>,
  pub status: ContributorStatusRow,
  pub suspended_until: Option<DateTime<Utc>>,
  pub status_reason: Option<String>,
  pub reputation: i16,
  pub attestation_status: AttestationStatusRow,
  pub attested_at: Option<DateTime<Utc>>,
  pub created_at: DateTime<Utc>,
  pub last_seen_at: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct ContributorListRow {
  #[sqlx(flatten)]
  pub contributor: ContributorRow,
  pub total: i64,
}
