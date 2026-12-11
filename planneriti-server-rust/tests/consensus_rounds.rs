mod common;

use chrono::{Duration, SubsecRound, Utc};
use pgtemp::PgTempDB;
use planneriti_server_rust::{
  db::{
    DatabaseError,
    models::quorum::consensus::round::{
      ConsensusResolutionRow, ConsensusRoundFilters, ConsensusRoundListQuery,
      ConsensusRoundStatusFilter, NewConsensusRound,
    },
    repositories::quorum::{ConsensusPolicyRepository, ConsensusRoundRepository},
  },
  domain::{
    quorum::contributor::{
      CandidateId, ConsensusPolicy, ConsensusResolution, ConsensusRoundId, ConsensusRoundStatus,
      NormalizationVersion, ScheduleKind,
    },
    schedule::date_override::Pagination,
  },
};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn accepted_round_copies_its_winning_payload_and_can_only_close_once() {
  let pg = PgTempDB::async_new().await;
  let mut config = common::postgres_config_from_pg(&pg, "postgres");
  config.pool.max_connections = 2;
  let database = common::connect_fresh(&pg, config).await;
  let policy = ConsensusPolicy {
    min_duration: Duration::minutes(1),
    max_duration: Duration::minutes(5),
    min_contributors: 2,
    min_winning_votes: 2,
    min_established_supporters: 1,
    min_agreement_bps: 8000,
  };
  let policy_id = database.find_or_create_policy(&policy).await.unwrap();
  let opened_at = (Utc::now() - Duration::minutes(2)).trunc_subsecs(6);
  let round_id = ConsensusRoundId(Uuid::new_v4());
  let other_round_id = ConsensusRoundId(Uuid::new_v4());
  for (id, schedule_kind) in [
    (round_id, ScheduleKind::Exam),
    (other_round_id, ScheduleKind::Thesis),
  ] {
    database
      .create_round(NewConsensusRound {
        id,
        schedule_kind,
        opened_at,
        policy_id,
        normalization_version: NormalizationVersion(u16::MAX),
      })
      .await
      .unwrap();
  }

  let payload = json!({"entries": [{"course": "Algorithms", "room": "101"}]});
  let winner = CandidateId(Uuid::new_v4());
  let other_candidate = CandidateId(Uuid::new_v4());
  for (id, round) in [(winner, round_id), (other_candidate, other_round_id)] {
    sqlx::query(
      r#"
      INSERT INTO schedule_candidates (
        id, round_id, content_hash, normalization_version, payload, entry_count, created_at
      ) VALUES ($1, $2, $3, $4, $5, 1, $6)
      "#,
    )
    .bind(id.0)
    .bind(round.0)
    .bind([0_u8; 32])
    .bind(i32::from(u16::MAX))
    .bind(&payload)
    .bind(opened_at)
    .execute(&database.0)
    .await
    .unwrap();
  }

  let acceptance = |winning_candidate_id| ConsensusResolution::Accepted {
    winning_candidate_id,
  };
  assert!(matches!(
    database
      .finalize_round(round_id, acceptance(other_candidate))
      .await,
    Err(DatabaseError::ScheduleCandidateNotFound)
  ));
  let active = database
    .find_active_round(ScheduleKind::Exam)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(active.id, round_id);
  assert!(matches!(active.status, ConsensusRoundStatus::Open));
  let latest = database
    .find_latest_round(ScheduleKind::Thesis)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(latest.id, other_round_id);
  assert_eq!(latest.schedule_kind, ScheduleKind::Thesis);

  let (first, second) = tokio::join!(
    database.finalize_round(round_id, acceptance(winner)),
    database.finalize_round(round_id, acceptance(winner)),
  );
  let (first, second) = (first.unwrap(), second.unwrap());
  assert_ne!(first.is_some(), second.is_some());
  let closed = first.or(second).unwrap();
  assert_eq!(closed.id, round_id);
  assert_eq!(closed.policy, policy);
  assert_eq!(closed.normalization_version, NormalizationVersion(u16::MAX));
  let ConsensusRoundStatus::Closed {
    closed_at,
    resolution: ConsensusResolution::Accepted {
      winning_candidate_id,
    },
  } = closed.status
  else {
    panic!("expected an accepted round");
  };
  assert_eq!(winning_candidate_id, winner);

  assert!(
    database
      .finalize_round(round_id, ConsensusResolution::Cancelled)
      .await
      .unwrap()
      .is_none()
  );
  assert!(
    database
      .finalize_round(ConsensusRoundId(Uuid::new_v4()), acceptance(winner))
      .await
      .unwrap()
      .is_none()
  );
  let stored: (serde_json::Value, chrono::DateTime<Utc>) =
    sqlx::query_as("SELECT result, closed_at FROM consensus_rounds WHERE id = $1")
      .bind(round_id.0)
      .fetch_one(&database.0)
      .await
      .unwrap();
  assert_eq!(stored, (payload, closed_at));
  assert!(
    database
      .find_active_round(ScheduleKind::Exam)
      .await
      .unwrap()
      .is_none()
  );
}

#[tokio::test]
async fn finalized_rounds_use_schema_statuses_and_remain_readable() {
  let pg = PgTempDB::async_new().await;
  let config = common::postgres_config_from_pg(&pg, "postgres");
  let database = common::connect_fresh(&pg, config).await;
  let policy_id = database
    .find_or_create_policy(&ConsensusPolicy {
      min_duration: Duration::zero(),
      max_duration: Duration::minutes(1),
      min_contributors: 1,
      min_winning_votes: 1,
      min_established_supporters: 0,
      min_agreement_bps: 10000,
    })
    .await
    .unwrap();

  for (resolution, expected_status, expected_resolution) in [
    (
      ConsensusResolution::NoQuorum,
      ConsensusRoundStatusFilter::NoQuorum,
      ConsensusResolutionRow::NoQuorum,
    ),
    (
      ConsensusResolution::Rejected,
      ConsensusRoundStatusFilter::Rejected,
      ConsensusResolutionRow::Rejected,
    ),
    (
      ConsensusResolution::Cancelled,
      ConsensusRoundStatusFilter::Cancelled,
      ConsensusResolutionRow::Cancelled,
    ),
  ] {
    let id = ConsensusRoundId(Uuid::new_v4());
    database
      .create_round(NewConsensusRound {
        id,
        schedule_kind: ScheduleKind::Exam,
        opened_at: Utc::now() - Duration::minutes(2),
        policy_id,
        normalization_version: NormalizationVersion(1),
      })
      .await
      .unwrap();

    assert!(
      database
        .finalize_round(id, resolution)
        .await
        .unwrap()
        .is_some()
    );

    let stored: (ConsensusRoundStatusFilter, ConsensusResolutionRow, bool) = sqlx::query_as(
      "SELECT status, resolution, result IS NULL FROM consensus_rounds WHERE id = $1",
    )
    .bind(id.0)
    .fetch_one(&database.0)
    .await
    .unwrap();
    assert_eq!(stored, (expected_status, expected_resolution, true));

    // Older rows with these statuses may lack an explicit resolution.
    sqlx::query("UPDATE consensus_rounds SET resolution = NULL WHERE id = $1")
      .bind(id.0)
      .execute(&database.0)
      .await
      .unwrap();
    let round = database.find_round(id).await.unwrap().unwrap();
    let ConsensusRoundStatus::Closed {
      resolution: stored_resolution,
      ..
    } = round.status
    else {
      panic!("expected a closed round");
    };
    assert_eq!(stored_resolution, resolution);

    let rounds = database
      .list_rounds(ConsensusRoundListQuery {
        filters: ConsensusRoundFilters {
          schedule_kind: Some(ScheduleKind::Exam),
          status: Some(expected_status),
        },
        ..Default::default()
      })
      .await
      .unwrap();
    assert_eq!(rounds.total, 1);
    assert_eq!(rounds.items[0].id, id);
  }

  let rounds = database
    .list_rounds(ConsensusRoundListQuery {
      filters: ConsensusRoundFilters {
        schedule_kind: Some(ScheduleKind::Exam),
        status: Some(ConsensusRoundStatusFilter::NoQuorum),
      },
      pagination: Pagination::new(Some(2), Some(1)),
      ..Default::default()
    })
    .await
    .unwrap();
  assert!(rounds.items.is_empty());
  assert_eq!(rounds.total, 1);
}
