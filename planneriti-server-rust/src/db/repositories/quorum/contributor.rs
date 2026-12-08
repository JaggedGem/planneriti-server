use chrono::{DateTime, Utc};

use crate::{
  common::PaginatedResult,
  db::{
    DatabaseResult,
    models::quorum::contributor::{ContributorListQuery, NewContributor},
  },
  domain::quorum::contributor::{
    AttestationStatus, Contributor, ContributorId, ContributorPublicKey, ContributorStatus,
  },
};

pub trait ContributorRepository: Send + Sync {
  /// Creates an active contributor and initializes their last-seen time to the creation time.
  fn create(
    &self,
    contributor: NewContributor,
  ) -> impl Future<Output = DatabaseResult<Contributor>> + Send;

  fn find_by_id(
    &self,
    id: ContributorId,
  ) -> impl Future<Output = DatabaseResult<Option<Contributor>>> + Send;

  fn find_by_public_key(
    &self,
    public_key: &ContributorPublicKey,
  ) -> impl Future<Output = DatabaseResult<Option<Contributor>>> + Send;

  fn list(
    &self,
    query: ContributorListQuery,
  ) -> impl Future<Output = DatabaseResult<PaginatedResult<Contributor>>> + Send;

  fn update_last_seen(
    &self,
    id: ContributorId,
    last_seen_at: DateTime<Utc>,
  ) -> impl Future<Output = DatabaseResult<()>> + Send;

  fn update_attestation(
    &self,
    id: ContributorId,
    status: AttestationStatus,
    attested_at: Option<DateTime<Utc>>,
  ) -> impl Future<Output = DatabaseResult<Option<Contributor>>> + Send;

  fn set_status(
    &self,
    id: ContributorId,
    status: ContributorStatus,
  ) -> impl Future<Output = DatabaseResult<Option<Contributor>>> + Send;
}
