mod common;

use chrono::{Duration, SubsecRound, Utc};
use pgtemp::PgTempDB;
use planneriti_server_rust::{
  db::{
    ConstraintKind, DatabaseError,
    models::quorum::{
      consensus::round::NewConsensusRound,
      publication::{
        NewSchedulePublication, PublicationFilters, PublicationListQuery, PublicationSortField,
        PublicationSorting,
      },
      snapshot::NewScheduleSnapshot,
    },
    repositories::quorum::{
      ConsensusPolicyRepository, ConsensusRoundRepository, SchedulePublicationRepository,
      ScheduleSnapshotRepository,
    },
  },
  domain::{
    admin::session::AdminId,
    quorum::contributor::{
      CandidateId, ConsensusPolicy, ConsensusResolution, ConsensusRoundId, NormalizationVersion,
      ScheduleContentHash, ScheduleKind, SchedulePayload, SchedulePublicationActor,
      SchedulePublicationId, SchedulePublicationReason, SchedulePublicationStatus,
      ScheduleSnapshotId, ScheduleSnapshotSource,
    },
    schedule::date_override::{Pagination, SortDirection},
  },
};
use uuid::Uuid;

#[tokio::test]
async fn publications_preserve_history_and_replace_current_atomically() {
  let pg = PgTempDB::async_new().await;
  let database = common::connect_fresh(&pg, common::postgres_config_from_pg(&pg, "postgres")).await;
  let now = Utc::now().trunc_subsecs(6);
  let next = now + Duration::minutes(1);
  let admin = AdminId(Uuid::new_v4());
  let round_id = ConsensusRoundId(Uuid::new_v4());
  let version = NormalizationVersion(1);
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
  database
    .create_round(NewConsensusRound {
      id: round_id,
      schedule_kind: ScheduleKind::Exam,
      opened_at: now,
      policy_id,
      normalization_version: version,
    })
    .await
    .unwrap();
  let candidate_id = CandidateId(Uuid::new_v4());
  let content_hash = ScheduleContentHash([1; 32]);
  sqlx::query(
    r#"
    INSERT INTO schedule_candidates (
      id, round_id, content_hash, normalization_version, payload, entry_count, created_at
    ) VALUES ($1, $2, $3, $4, '{}'::jsonb, 1, $5)
    "#,
  )
  .bind(candidate_id.0)
  .bind(round_id.0)
  .bind(content_hash.0)
  .bind(i32::from(version.0))
  .bind(now)
  .execute(&database.0)
  .await
  .unwrap();
  assert!(
    database
      .finalize_round(
        round_id,
        ConsensusResolution::Accepted {
          winning_candidate_id: candidate_id,
        },
      )
      .await
      .unwrap()
      .is_some()
  );

  let exam_snapshot = ScheduleSnapshotId(Uuid::new_v4());
  let thesis_snapshot = ScheduleSnapshotId(Uuid::new_v4());
  let consensus_source = ScheduleSnapshotSource::Consensus {
    round_id,
    candidate_id,
  };
  for (id, schedule_kind, source) in [
    (exam_snapshot, ScheduleKind::Exam, consensus_source),
    (
      thesis_snapshot,
      ScheduleKind::Thesis,
      ScheduleSnapshotSource::AdminVerified { verified_by: admin },
    ),
  ] {
    ScheduleSnapshotRepository::create(
      &database,
      NewScheduleSnapshot {
        id,
        schedule_kind,
        content_hash,
        normalization_version: version,
        payload: SchedulePayload::default(),
        created_at: now,
        source,
      },
    )
    .await
    .unwrap();
  }

  let initial = NewSchedulePublication {
    id: SchedulePublicationId(Uuid::new_v4()),
    schedule_kind: ScheduleKind::Exam,
    snapshot_id: exam_snapshot,
    reason: SchedulePublicationReason::InitialPublication,
    published_at: now,
    verified_at: now,
    published_by: SchedulePublicationActor::System,
  };
  let first = SchedulePublicationRepository::create(&database, initial.clone())
    .await
    .unwrap();
  assert_eq!(first.reason, initial.reason);
  assert_eq!(first.published_by, initial.published_by);
  let current = database
    .find_current_with_snapshot(ScheduleKind::Exam)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(current.publication.id, first.id);
  assert_eq!(current.snapshot.id, exam_snapshot);
  assert_eq!(current.snapshot.source, consensus_source);

  let newer_snapshot = ScheduleSnapshotRepository::create(
    &database,
    NewScheduleSnapshot {
      id: ScheduleSnapshotId(Uuid::new_v4()),
      schedule_kind: ScheduleKind::Exam,
      content_hash,
      normalization_version: version,
      payload: SchedulePayload::default(),
      created_at: next,
      source: ScheduleSnapshotSource::AdminVerified { verified_by: admin },
    },
  )
  .await
  .unwrap();
  assert_eq!(
    database
      .find_by_hash(ScheduleKind::Exam, version, &content_hash)
      .await
      .unwrap()
      .unwrap()
      .id,
    newer_snapshot.id,
  );

  let thesis_id = SchedulePublicationId(Uuid::new_v4());
  SchedulePublicationRepository::create(
    &database,
    NewSchedulePublication {
      id: thesis_id,
      schedule_kind: ScheduleKind::Thesis,
      snapshot_id: thesis_snapshot,
      ..initial.clone()
    },
  )
  .await
  .unwrap();

  let replacement = NewSchedulePublication {
    id: SchedulePublicationId(Uuid::new_v4()),
    reason: SchedulePublicationReason::ConsensusAccepted { round_id },
    published_at: next,
    verified_at: now - Duration::minutes(1),
    published_by: SchedulePublicationActor::Admin(admin),
    ..initial
  };
  assert!(matches!(
    SchedulePublicationRepository::create(&database, replacement.clone()).await,
    Err(DatabaseError::Constraint {
      kind: ConstraintKind::Unique,
      ..
    })
  ));
  assert!(matches!(
    database
      .replace_current(NewSchedulePublication {
        snapshot_id: thesis_snapshot,
        ..replacement.clone()
      })
      .await,
    Err(DatabaseError::Constraint {
      kind: ConstraintKind::ForeignKey,
      ..
    })
  ));
  let current = database
    .find_current(ScheduleKind::Exam)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(current.id, first.id);
  assert!(current.is_active());

  let second = database.replace_current(replacement.clone()).await.unwrap();
  assert_eq!(second.reason, replacement.reason);
  assert_eq!(second.published_by, replacement.published_by);
  assert_eq!(second.verified_at, replacement.verified_at);
  let historical = SchedulePublicationRepository::find_by_id(&database, first.id)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(
    historical.status,
    SchedulePublicationStatus::Superseded {
      superseded_at: next
    }
  );

  let mut query = PublicationListQuery {
    filters: PublicationFilters {
      schedule_kind: Some(ScheduleKind::Exam),
      ..Default::default()
    },
    pagination: Pagination::new(Some(1), Some(1)),
    ..Default::default()
  };
  let history = database.list_history(query.clone()).await.unwrap();
  assert_eq!(history.total, 2);
  assert_eq!(history.items[0].id, second.id);
  query.sorting = PublicationSorting {
    field: PublicationSortField::VerifiedAt,
    direction: SortDirection::Desc,
  };
  assert_eq!(
    database.list_history(query.clone()).await.unwrap().items[0].id,
    first.id
  );
  query.sorting.direction = SortDirection::Asc;
  assert_eq!(
    database.list_history(query.clone()).await.unwrap().items[0].id,
    second.id
  );

  query.filters.schedule_kind = None;
  query.filters.snapshot_id = Some(exam_snapshot);
  query.filters.is_active = Some(true);
  let active = database.list_history(query.clone()).await.unwrap();
  assert_eq!(active.total, 1);
  assert_eq!(active.items[0].id, second.id);
  query.filters.is_active = Some(false);
  let inactive = database.list_history(query.clone()).await.unwrap();
  assert_eq!(inactive.total, 1);
  assert_eq!(inactive.items[0].id, first.id);
  query.pagination.page = 2;
  let past_end = database.list_history(query).await.unwrap();
  assert!(past_end.items.is_empty());
  assert_eq!(
    (past_end.total, past_end.page, past_end.per_page),
    (1, 2, 1)
  );

  let retired = database
    .supersede_current(ScheduleKind::Exam, next)
    .await
    .unwrap()
    .unwrap();
  assert_eq!(retired.id, second.id);
  assert!(!retired.is_active());
  assert!(
    database
      .supersede_current(ScheduleKind::Exam, next)
      .await
      .unwrap()
      .is_none()
  );
  assert!(
    database
      .find_current(ScheduleKind::Exam)
      .await
      .unwrap()
      .is_none()
  );
  assert!(
    database
      .find_current_with_snapshot(ScheduleKind::Exam)
      .await
      .unwrap()
      .is_none()
  );
  assert_eq!(
    database
      .find_current(ScheduleKind::Thesis)
      .await
      .unwrap()
      .unwrap()
      .id,
    thesis_id
  );
}
