mod common;

use chrono::{DateTime, Duration, SubsecRound, Utc};
use pgtemp::PgTempDB;
use planneriti_server_rust::{
  db::{
    Database,
    repositories::admin_session::{AdminSessionRepository, SessionPolicy},
  },
  domain::admin::session::{AdminId, NewAdminSession},
};
use pretty_assertions::assert_eq;
use secrecy::{ExposeSecret, SecretString};
use uuid::Uuid;

fn policy() -> SessionPolicy {
  SessionPolicy {
    idle_timeout: Duration::minutes(30),
    max_lifetime: Duration::hours(8),
    retention: Duration::days(30),
    last_used_update_interval: Duration::minutes(5),
    max_active_sessions: 3,
  }
}

async fn setup() -> (Database, PgTempDB) {
  let pg = PgTempDB::async_new().await;
  let config = common::postgres_config_from_pg(&pg, "planneriti_test");
  let database = common::connect_fresh(&pg, config).await;
  (database, pg)
}

fn new_session(
  username: &str,
  token_hash: &str,
  created_at: DateTime<Utc>,
  last_used_at: DateTime<Utc>,
) -> NewAdminSession {
  NewAdminSession {
    id: AdminId(Uuid::new_v4()),
    username: username.into(),
    token_hash: token_hash.into(),
    created_at,
    last_used_at,
  }
}

#[tokio::test]
async fn create_persists_the_provided_session_id() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let session = new_session("alice", "token-a", now, now);
  let id = session.id;
  database.create(session, &policy()).await.unwrap();

  let found = database
    .find_valid(&SecretString::from("token-a".to_string()), &policy())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(found.id, id);
  assert_ne!(found.id, AdminId(Uuid::nil()));
  assert_eq!(found.username, "alice");
  assert_eq!(found.token_hash.expose_secret(), "token-a");
  assert_eq!(found.created_at, now);
  assert_eq!(found.last_used_at, now);
  database.close().await;
}

#[tokio::test]
async fn find_valid_returns_none_for_unknown_token() {
  let (database, _pg) = setup().await;
  let found = database
    .find_valid(&SecretString::from("unknown".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn revoked_session_is_not_valid() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  database
    .create(new_session("alice", "token-a", now, now), &policy())
    .await
    .unwrap();
  let id = database
    .find_valid(&SecretString::from("token-a".to_string()), &policy())
    .await
    .unwrap()
    .unwrap()
    .id;

  database.revoke(id.0).await.unwrap();

  let found = database
    .find_valid(&SecretString::from("token-a".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn revoke_only_marks_non_revoked_sessions() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  database
    .create(new_session("alice", "token-a", now, now), &policy())
    .await
    .unwrap();
  let id = database
    .find_valid(&SecretString::from("token-a".to_string()), &policy())
    .await
    .unwrap()
    .unwrap()
    .id;

  database.revoke(id.0).await.unwrap();
  database.revoke(id.0).await.unwrap();

  let found = database
    .find_valid(&SecretString::from("token-a".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn session_older_than_max_lifetime_is_not_valid() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let expired = now - policy().max_lifetime - Duration::seconds(1);
  database
    .create(new_session("alice", "token-old", expired, now), &policy())
    .await
    .unwrap();

  let found = database
    .find_valid(&SecretString::from("token-old".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn session_at_exact_max_lifetime_is_not_valid() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let boundary = now - policy().max_lifetime;
  database
    .create(
      new_session("alice", "token-boundary", boundary, now),
      &policy(),
    )
    .await
    .unwrap();

  let found = database
    .find_valid(&SecretString::from("token-boundary".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn session_just_within_max_lifetime_is_valid() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let created = now - policy().max_lifetime + Duration::seconds(1);
  database
    .create(new_session("alice", "token-valid", created, now), &policy())
    .await
    .unwrap();

  let found = database
    .find_valid(&SecretString::from("token-valid".to_string()), &policy())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(found.username, "alice");
  database.close().await;
}

#[tokio::test]
async fn session_idle_longer_than_idle_timeout_is_not_valid() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let last_used = now - policy().idle_timeout - Duration::seconds(1);
  database
    .create(
      new_session("alice", "token-idle", now, last_used),
      &policy(),
    )
    .await
    .unwrap();

  let found = database
    .find_valid(&SecretString::from("token-idle".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn session_at_exact_idle_timeout_is_not_valid() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let boundary = now - policy().idle_timeout;
  database
    .create(
      new_session("alice", "token-boundary", now, boundary),
      &policy(),
    )
    .await
    .unwrap();

  let found = database
    .find_valid(&SecretString::from("token-boundary".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn find_valid_updates_last_used_when_stale_beyond_interval() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let stale = now - Duration::minutes(10);
  database
    .create(new_session("alice", "token-stale", now, stale), &policy())
    .await
    .unwrap();

  let found = database
    .find_valid(&SecretString::from("token-stale".to_string()), &policy())
    .await
    .unwrap()
    .unwrap();
  assert!(found.last_used_at > stale);
  assert!(found.last_used_at <= Utc::now() + Duration::seconds(1));
  database.close().await;
}

#[tokio::test]
async fn find_valid_keeps_last_used_within_update_interval() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let fresh = now - Duration::minutes(1);
  database
    .create(new_session("alice", "token-fresh", now, fresh), &policy())
    .await
    .unwrap();

  let found = database
    .find_valid(&SecretString::from("token-fresh".to_string()), &policy())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(found.last_used_at, fresh);
  database.close().await;
}

#[tokio::test]
async fn delete_expired_removes_only_revoked_sessions_past_retention() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let old_revoked = now - Duration::days(31);

  let mut ids = Vec::new();
  for token in ["t1", "t2", "t3"] {
    database
      .create(new_session("alice", token, now, now), &policy())
      .await
      .unwrap();
    let id = database
      .find_valid(&SecretString::from(token.to_string()), &policy())
      .await
      .unwrap()
      .unwrap()
      .id;
    ids.push(id);
    database.revoke(id.0).await.unwrap();
  }

  let pool = &database.0;
  for id in &ids[..2] {
    sqlx::query("UPDATE admin_sessions SET revoked_at = $1 WHERE id = $2")
      .bind(old_revoked)
      .bind(id.0.to_string())
      .execute(pool)
      .await
      .unwrap();
  }

  database.delete_expired(&policy()).await.unwrap();

  let remaining: Vec<String> =
    sqlx::query_scalar("SELECT token_hash FROM admin_sessions ORDER BY token_hash")
      .fetch_all(pool)
      .await
      .unwrap();
  assert_eq!(remaining, vec!["t3".to_string()]);
  database.close().await;
}

#[tokio::test]
async fn delete_expired_purges_non_revoked_expired_sessions() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  // 31 days old: past both max_lifetime (8h) and idle_timeout (30m).
  let old = now - Duration::days(31);
  database
    .create(new_session("alice", "active", old, old), &policy())
    .await
    .unwrap();

  database.delete_expired(&policy()).await.unwrap();

  let found = database
    .find_valid(&SecretString::from("active".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  let pool = &database.0;
  // Expired non-revoked sessions are purged, not retained.
  let count: i64 = sqlx::query_scalar("SELECT count(*) FROM admin_sessions")
    .fetch_one(pool)
    .await
    .unwrap();
  assert_eq!(count, 0);
  database.close().await;
}

#[tokio::test]
async fn create_revokes_oldest_sessions_when_exceeding_max_active_sessions() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  let mut ids = Vec::new();
  for (index, token) in ["t0", "t1", "t2"].iter().enumerate() {
    let created = now - Duration::seconds(index as i64);
    database
      .create(new_session("alice", token, created, created), &policy())
      .await
      .unwrap();
    let id = database
      .find_valid(&SecretString::from(token.to_string()), &policy())
      .await
      .unwrap()
      .unwrap()
      .id;
    ids.push(id);
  }

  // The policy allows 3 active sessions, so a fourth revokes the oldest one
  // (t2 was created and last used first).
  let revoked = database
    .create(new_session("alice", "t3", now, now), &policy())
    .await
    .unwrap();
  assert_eq!(
    revoked
      .iter()
      .map(|hash| hash.expose_secret().to_owned())
      .collect::<Vec<_>>(),
    vec!["t2".to_owned()]
  );
  assert!(
    database
      .find_valid(&SecretString::from("t2".to_string()), &policy())
      .await
      .unwrap()
      .is_none()
  );
  for token in ["t0", "t1", "t3"] {
    assert!(
      database
        .find_valid(&SecretString::from(token.to_string()), &policy())
        .await
        .unwrap()
        .is_some(),
      "{token}"
    );
  }
  database.close().await;
}

#[tokio::test]
async fn create_within_the_limit_revokes_nothing() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  for (index, token) in ["t0", "t1"].iter().enumerate() {
    let created = now - Duration::seconds(index as i64);
    let revoked = database
      .create(new_session("alice", token, created, created), &policy())
      .await
      .unwrap();
    assert!(revoked.is_empty());
  }
  database.close().await;
}

#[tokio::test]
async fn create_does_not_count_expired_sessions_against_the_limit() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  // Two idle-expired sessions exist, so they must not force a revocation.
  for index in 0..2 {
    let idle = now - policy().idle_timeout - Duration::seconds(10 - index);
    database
      .create(
        new_session("alice", &format!("expired-{index}"), now, idle),
        &policy(),
      )
      .await
      .unwrap();
  }

  let revoked = database
    .create(new_session("alice", "fresh", now, now), &policy())
    .await
    .unwrap();
  assert!(revoked.is_empty());
  assert!(
    database
      .find_valid(&SecretString::from("fresh".to_string()), &policy())
      .await
      .unwrap()
      .is_some()
  );
  database.close().await;
}

#[tokio::test]
async fn sessions_are_scoped_per_username() {
  let (database, _pg) = setup().await;
  let now = Utc::now().trunc_subsecs(6);
  for (index, username) in ["alice", "bob", "carol", "dave"].iter().enumerate() {
    let created = now - Duration::seconds(index as i64);
    let token = format!("token-{username}");
    let revoked = database
      .create(new_session(username, &token, created, created), &policy())
      .await
      .unwrap();
    assert!(revoked.is_empty(), "{username}");
  }
  database.close().await;
}

#[tokio::test]
async fn delete_expired_with_no_sessions_is_a_noop() {
  let (database, _pg) = setup().await;
  database.delete_expired(&policy()).await.unwrap();
  database.close().await;
}

#[tokio::test]
async fn scheduled_cleanup_retries_database_failure_then_removes_expired_sessions() {
  use std::{sync::Arc, time::Duration as StdDuration};

  use planneriti_server_rust::{cleanup::spawn_cleanup_task, shutdown::abort_cleanup};
  use tokio::{sync::mpsc, time};
  use tracing::{Event, Level, Subscriber};
  use tracing_subscriber::{Layer, layer::SubscriberExt};

  struct CleanupEvents(mpsc::UnboundedSender<Level>);

  impl<S: Subscriber> Layer<S> for CleanupEvents {
    fn on_event(&self, event: &Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
      let metadata = event.metadata();
      if metadata.target() == "planneriti_server_rust::cleanup" {
        let _ = self.0.send(*metadata.level());
      }
    }
  }

  let (database, _pg) = setup().await;
  let policy = policy();
  let now = Utc::now();
  let expired = new_session(
    "admin",
    "expired",
    now - Duration::days(31),
    now - Duration::days(31),
  );
  let active = new_session("admin", "active", now, now);
  database.create(expired, &policy).await.unwrap();
  database.create(active, &policy).await.unwrap();

  sqlx::query("ALTER TABLE admin_sessions RENAME TO temporarily_unavailable")
    .execute(&database.0)
    .await
    .unwrap();

  let retry_interval = StdDuration::from_secs(60);
  let (events, mut observed) = mpsc::unbounded_channel();
  let subscriber = tracing_subscriber::registry().with(CleanupEvents(events));
  let _subscriber_guard = tracing::subscriber::set_default(subscriber);

  time::pause();
  let task = spawn_cleanup_task(Arc::new(database.clone()), policy, retry_interval);
  let abort_handle = task.abort_handle();
  tokio::task::yield_now().await;
  assert!(observed.try_recv().is_err());
  time::advance(StdDuration::from_secs(24 * 60 * 60)).await;
  time::resume();
  assert_eq!(
    time::timeout(StdDuration::from_secs(5), observed.recv())
      .await
      .unwrap(),
    Some(Level::ERROR)
  );

  sqlx::query("ALTER TABLE temporarily_unavailable RENAME TO admin_sessions")
    .execute(&database.0)
    .await
    .unwrap();

  time::pause();
  time::advance(retry_interval).await;
  time::resume();
  assert_eq!(
    time::timeout(StdDuration::from_secs(5), observed.recv())
      .await
      .unwrap(),
    Some(Level::DEBUG)
  );
  let hashes: Vec<String> = sqlx::query_scalar("SELECT token_hash FROM admin_sessions")
    .fetch_all(&database.0)
    .await
    .unwrap();
  assert_eq!(hashes, ["active"]);

  abort_cleanup(task).await.unwrap();
  time::timeout(StdDuration::from_secs(5), async {
    while !abort_handle.is_finished() {
      tokio::task::yield_now().await;
    }
  })
  .await
  .unwrap();
}

#[tokio::test]
async fn concurrent_session_creation_enforces_one_account_limit() {
  let (database, _pg) = setup().await;
  let now = Utc::now();
  let start = std::sync::Arc::new(tokio::sync::Barrier::new(8));
  let mut logins = tokio::task::JoinSet::new();
  for index in 0..8 {
    let database = database.clone();
    let start = start.clone();
    logins.spawn(async move {
      let token = format!("concurrent-{index}");
      start.wait().await;
      database
        .create(new_session("alice", &token, now, now), &policy())
        .await
        .unwrap();
    });
  }
  while let Some(result) = logins.join_next().await {
    result.unwrap();
  }
  let active: i64 = sqlx::query_scalar(
    "SELECT COUNT(*) FROM admin_sessions WHERE username = 'alice' AND revoked_at IS NULL",
  )
  .fetch_one(&database.0)
  .await
  .unwrap();
  assert_eq!(active, policy().max_active_sessions);
}
