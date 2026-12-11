mod common;

use chrono::{Duration, SubsecRound, Utc};
use pgtemp::PgTempDB;
use planneriti_server_rust::{
  db::{
    Database, DatabaseError,
    repositories::quorum::{
      ConsensusPolicyRepository, ConsensusRoundRepository, ContributorRepository,
      NewConsensusRound, NewContributor, NewScheduleCandidate, NewScheduleObservation,
      NewSchedulePublication, NewScheduleSnapshot, ObservationFilters, ObservationListQuery,
      ReputationChange, ReputationRepository, ScheduleCandidateRepository,
      ScheduleObservationRepository, SchedulePublicationRepository, ScheduleSnapshotRepository,
    },
  },
  domain::{
    error::DomainError,
    quorum::{
      contributor::{
        AttestationStatus, CandidateId, ConsensusPolicy, ConsensusPolicyId, ConsensusResolution,
        ConsensusRoundId, ConsensusRoundStatus, ContributorId, ContributorPublicKey,
        ContributorReputation, InvalidationReason, NormalizationVersion, ObservationId,
        ObservationInvalidation, ObservationRequestHash, ObservationRequestId, ReputationDelta,
        ReputationEventActor, ReputationEventKind, ScheduleContentHash, ScheduleKind,
        SchedulePublicationActor, SchedulePublicationId, SchedulePublicationReason,
        ScheduleSnapshotId, ScheduleSnapshotSource, VotingPowerSnapshot, VotingWeight,
      },
      schedule::SchedulePayload,
    },
  },
};
use uuid::Uuid;

async fn create_contributor(db: &Database) -> ContributorId {
  let id = ContributorId(Uuid::new_v4());
  let created_at = (Utc::now() - Duration::days(1)).trunc_subsecs(6);
  let contributor = ContributorRepository::create(
    db,
    NewContributor {
      id,
      public_key: ContributorPublicKey([1; 32]),
      reputation: ContributorReputation::new(90).unwrap(),
      attestation_status: AttestationStatus::Unverified,
      attested_at: None,
      created_at,
    },
  )
  .await
  .unwrap();
  assert_eq!(contributor.reputation.get(), 90);
  assert_eq!(contributor.last_seen_at, created_at);
  id
}

#[tokio::test]
async fn consensus_repositories_compose_in_one_transaction() {
  let pg = PgTempDB::async_new().await;
  let mut config = common::postgres_config_from_pg(&pg, "postgres");
  config.pool.max_connections = 1;
  let db = common::connect_fresh(&pg, config).await;
  let contributor_id = create_contributor(&db).await;
  let now = Utc::now().trunc_subsecs(6);
  let kind = ScheduleKind::Exam;
  let round_id = ConsensusRoundId(Uuid::new_v4());
  let version = NormalizationVersion(1);
  let policy = ConsensusPolicy {
    min_duration: Duration::minutes(1),
    max_duration: Duration::minutes(5),
    min_contributors: 2,
    min_winning_votes: 2,
    min_established_supporters: 1,
    min_agreement_bps: 7500,
  };
  let policy_id = db.find_or_create_policy(&policy).await.unwrap();
  let other_policy_id = db
    .find_or_create_policy(&ConsensusPolicy {
      min_established_supporters: 2,
      ..policy.clone()
    })
    .await
    .unwrap();
  assert_ne!(policy_id, other_policy_id);
  assert_eq!(db.find_policy(policy_id).await.unwrap().unwrap(), policy);
  db.create_round(NewConsensusRound {
    id: round_id,
    schedule_kind: kind,
    opened_at: now - Duration::minutes(2),
    policy_id,
    normalization_version: version,
  })
  .await
  .unwrap();

  let payload: SchedulePayload = serde_json::from_value(serde_json::json!({
    "entries": [
      {"type": "exam", "group": "P-2241", "date": "2026-04-22", "subject": "Math", "room": "103", "time": "09:30"}
    ]
  }))
  .unwrap();
  let candidate_id = CandidateId(Uuid::new_v4());
  let content_hash = ScheduleContentHash([1; 32]);
  let candidate = NewScheduleCandidate {
    id: candidate_id,
    round_id,
    content_hash,
    normalization_version: version,
    payload: payload.clone(),
    entry_count: 1,
    created_at: now,
  };
  let mut untyped_candidate = candidate.clone();
  untyped_candidate.payload.entries[0].event_type = None;
  assert!(matches!(
    db.find_or_create_candidate(untyped_candidate).await,
    Err(DatabaseError::Domain(
      DomainError::RequiredScheduleEventType
    ))
  ));
  let mut wrong_kind_candidate = candidate.clone();
  wrong_kind_candidate.payload.entries[0].event_type = Some(ScheduleKind::Thesis);
  assert!(matches!(
    db.find_or_create_candidate(wrong_kind_candidate).await,
    Err(DatabaseError::Domain(
      DomainError::ScheduleEventTypeMismatch
    ))
  ));
  let observation = NewScheduleObservation {
    id: ObservationId(Uuid::new_v4()),
    round_id,
    candidate_id,
    contributor_id,
    request_id: ObservationRequestId(Uuid::new_v4()),
    request_hash: ObservationRequestHash([2; 32]),
    voting_power: VotingPowerSnapshot {
      weight: VotingWeight(2),
      is_established: true,
    },
    observed_at: now,
    submitted_at: now,
  };

  let mut tx = db.0.begin().await.unwrap();
  db.find_round_for_update(&mut tx, round_id)
    .await
    .unwrap()
    .unwrap();
  db.find_or_create_candidate_in_tx(&mut tx, candidate.clone())
    .await
    .unwrap();
  db.create_observation_in_tx(&mut tx, observation.clone())
    .await
    .unwrap();
  tx.rollback().await.unwrap();
  assert!(db.find_candidate(candidate_id).await.unwrap().is_none());
  assert!(db.find_observation(observation.id).await.unwrap().is_none());

  let mut tx = db.0.begin().await.unwrap();
  let round = db
    .find_round_for_update(&mut tx, round_id)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(round.policy, policy);
  db.find_contributor_for_update(&mut tx, contributor_id)
    .await
    .unwrap()
    .unwrap();
  db.find_or_create_candidate_in_tx(&mut tx, candidate)
    .await
    .unwrap();
  db.create_observation_in_tx(&mut tx, observation.clone())
    .await
    .unwrap();
  let stored = db
    .find_observation_by_request_in_tx(&mut tx, contributor_id, observation.request_id)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(stored.request_hash, observation.request_hash);
  let stored = db
    .find_contributor_observation_in_tx(&mut tx, round_id, contributor_id)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(stored.id, observation.id);
  let votes = db.aggregate_votes_in_tx(&mut tx, round_id).await.unwrap();
  assert_eq!(votes.len(), 1);
  assert_eq!(
    (
      votes[0].candidate_id,
      votes[0].established_count,
      votes[0].total_weight
    ),
    (candidate_id, 1, 2)
  );

  let winner = db
    .find_candidate_in_tx(&mut tx, candidate_id)
    .await
    .unwrap()
    .unwrap();
  let closed = db
    .finalize_round_in_tx(
      &mut tx,
      round_id,
      ConsensusResolution::Accepted {
        winning_candidate_id: candidate_id,
      },
    )
    .await
    .unwrap()
    .unwrap();
  assert!(matches!(closed.status, ConsensusRoundStatus::Closed { .. }));
  let snapshot = NewScheduleSnapshot {
    id: ScheduleSnapshotId(Uuid::new_v4()),
    schedule_kind: kind,
    content_hash: winner.content_hash,
    normalization_version: version,
    payload: winner.payload,
    source: ScheduleSnapshotSource::Consensus {
      round_id,
      candidate_id,
    },
    created_at: now,
  };
  let mut wrong_kind_snapshot = snapshot.clone();
  wrong_kind_snapshot.payload.entries[0].event_type = Some(ScheduleKind::Thesis);
  assert!(matches!(
    db.create_snapshot_in_tx(&mut tx, wrong_kind_snapshot).await,
    Err(DatabaseError::Domain(
      DomainError::ScheduleEventTypeMismatch
    ))
  ));
  let snapshot = db.create_snapshot_in_tx(&mut tx, snapshot).await.unwrap();
  db.replace_current_in_tx(
    &mut tx,
    NewSchedulePublication {
      id: SchedulePublicationId(Uuid::new_v4()),
      schedule_kind: kind,
      snapshot_id: snapshot.id,
      reason: SchedulePublicationReason::ConsensusAccepted { round_id },
      published_at: now,
      verified_at: now,
      published_by: SchedulePublicationActor::System,
    },
  )
  .await
  .unwrap();
  tx.commit().await.unwrap();
  assert_eq!(
    db.find_current_with_snapshot(kind)
      .await
      .unwrap()
      .unwrap()
      .snapshot
      .payload,
    payload
  );
  assert!(matches!(
    db.create_observation(observation.clone()).await,
    Err(DatabaseError::ConsensusRoundNotOpen)
  ));
  assert_eq!(db.count_successful_rounds(contributor_id).await.unwrap(), 1);
  db.invalidate_observation(
    observation.id,
    ObservationInvalidation {
      invalidated_at: now,
      reason: InvalidationReason::AdministrativeAction,
    },
  )
  .await
  .unwrap()
  .unwrap();
  let invalidated = db
    .list_observations(ObservationListQuery {
      filters: ObservationFilters {
        is_invalidated: Some(true),
        ..Default::default()
      },
      ..Default::default()
    })
    .await
    .unwrap();
  assert_eq!(invalidated.total, 1);
  assert_eq!(invalidated.items[0].id, observation.id);
  assert_eq!(db.count_successful_rounds(contributor_id).await.unwrap(), 0);
}

#[tokio::test]
async fn existing_rounds_keep_their_policy_when_the_established_threshold_is_added() {
  let pg = PgTempDB::async_new().await;
  let config = common::postgres_config_from_pg(&pg, &common::fresh_database_name());
  common::create_database(&pg, &config).await;
  let db = Database::connect(&config).await.unwrap();
  sqlx::migrate!().run_to(17, &db.0).await.unwrap();
  let policy_id: i64 = sqlx::query_scalar(
    r#"
    INSERT INTO consensus_policies (
      min_duration_micros, max_duration_micros, min_contributors,
      min_winning_votes, min_agreement_bps
    ) VALUES (60000000, 300000000, 3, 2, 7500) RETURNING id
    "#,
  )
  .fetch_one(&db.0)
  .await
  .unwrap();
  let round_id = ConsensusRoundId(Uuid::new_v4());
  sqlx::query(
    r#"
    INSERT INTO consensus_rounds (
      id, schedule_kind, status, opened_at, min_close_at, expires_at, normalization_version, policy_id
    ) VALUES ($1, 'exam', 'collecting', now(), now() + interval '1 minute',
      now() + interval '5 minutes', 1, $2)
    "#,
  )
  .bind(round_id.0)
  .bind(policy_id)
  .execute(&db.0)
  .await
  .unwrap();

  db.migrate().await.unwrap();
  let existing_round = db.find_round(round_id).await.unwrap().unwrap();
  assert_eq!(existing_round.policy.min_established_supporters, 0);
  assert_eq!(existing_round.policy.min_contributors, 3);
  assert_eq!(
    db.find_or_create_policy(&existing_round.policy)
      .await
      .unwrap(),
    ConsensusPolicyId(policy_id),
  );
}

#[tokio::test]
async fn reputation_batches_store_effective_deltas_and_reward_queries_skip_penalties() {
  let pg = PgTempDB::async_new().await;
  let db = common::connect_fresh(&pg, common::postgres_config_from_pg(&pg, "postgres")).await;
  let id = create_contributor(&db).await;
  let kind = ScheduleKind::Exam;
  let round_id = ConsensusRoundId(Uuid::new_v4());
  let policy_id = db
    .find_or_create_policy(&ConsensusPolicy {
      min_duration: Duration::minutes(1),
      max_duration: Duration::minutes(5),
      min_contributors: 1,
      min_winning_votes: 1,
      min_established_supporters: 0,
      min_agreement_bps: 7500,
    })
    .await
    .unwrap();
  db.create_round(NewConsensusRound {
    id: round_id,
    schedule_kind: kind,
    opened_at: Utc::now(),
    policy_id,
    normalization_version: NormalizationVersion(1),
  })
  .await
  .unwrap();
  let change = |kind, delta| ReputationChange {
    contributor_id: id,
    kind,
    delta: ReputationDelta(delta),
    reason: None,
    created_by: ReputationEventActor::System,
  };
  let events = db
    .apply_changes(vec![
      change(
        ReputationEventKind::ConsensusAgreement { round_id },
        i32::MAX,
      ),
      change(
        ReputationEventKind::ConsensusDisagreement { round_id },
        i32::MIN,
      ),
    ])
    .await
    .unwrap();
  assert_eq!(events[0].delta(), ReputationDelta(10));
  assert_eq!(events[1].delta(), ReputationDelta(-100));
  assert_eq!(
    ContributorRepository::find_by_id(&db, id)
      .await
      .unwrap()
      .unwrap()
      .reputation
      .get(),
    0
  );
  assert_eq!(
    db.find_event(events[1].id).await.unwrap().unwrap().id,
    events[1].id
  );
  assert_eq!(
    db.find_last_reward(id, kind).await.unwrap().unwrap().id,
    events[0].id
  );
  assert_eq!(
    db.find_round_reward(id, round_id)
      .await
      .unwrap()
      .unwrap()
      .id,
    events[0].id
  );
}
