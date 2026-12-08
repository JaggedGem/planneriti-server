use chrono::{DateTime, Utc};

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
