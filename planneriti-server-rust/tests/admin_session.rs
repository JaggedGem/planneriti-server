use chrono::{DateTime, Duration, Utc};
use planneriti_server_rust::{
  config::{DatabaseConfig, PoolConfig},
  db::Database,
  db::repositories::admin_session::{AdminSessionRepository, SessionPolicy},
  domain::admin::session::NewAdminSession,
};
use pretty_assertions::assert_eq;
use secrecy::{ExposeSecret, SecretString};
use tempfile::tempdir;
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

async fn setup() -> (tempfile::TempDir, Database) {
  let directory = tempdir().unwrap();
  let config = DatabaseConfig::Sqlite {
    path: directory.path().join("admin_sessions.db"),
    pool: PoolConfig {
      max_connections: 1,
      ..Default::default()
    },
  };
  let database = Database::connect(&config, true).await.unwrap();
  database.migrate().await.unwrap();
  (directory, database)
}

fn new_session(
  username: &str,
  token_hash: &str,
  created_at: DateTime<Utc>,
  last_used_at: DateTime<Utc>,
) -> NewAdminSession {
  NewAdminSession {
    id: Uuid::new_v4(),
    username: username.into(),
    token_hash: token_hash.into(),
    created_at,
    last_used_at,
  }
}

#[tokio::test]
async fn create_persists_the_provided_session_id() {
  let (_directory, database) = setup().await;
  let now = Utc::now();
  let session = new_session("alice", "token-a", now, now);
  let id = session.id;
  database.create(session, &policy()).await.unwrap();

  let found = database
    .find_valid(&SecretString::from("token-a".to_string()), &policy())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(found.id, id);
  assert_ne!(found.id, Uuid::nil());
  assert_eq!(found.username, "alice");
  assert_eq!(found.token_hash.expose_secret(), "token-a");
  assert_eq!(found.created_at, now);
  assert_eq!(found.last_used_at, now);
  database.close().await;
}

#[tokio::test]
async fn find_valid_returns_none_for_unknown_token() {
  let (_directory, database) = setup().await;
  let found = database
    .find_valid(&SecretString::from("unknown".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn revoked_session_is_not_valid() {
  let (_directory, database) = setup().await;
  let now = Utc::now();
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

  database.revoke(id).await.unwrap();

  let found = database
    .find_valid(&SecretString::from("token-a".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn revoke_only_marks_non_revoked_sessions() {
  let (_directory, database) = setup().await;
  let now = Utc::now();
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

  database.revoke(id).await.unwrap();
  database.revoke(id).await.unwrap();

  let found = database
    .find_valid(&SecretString::from("token-a".to_string()), &policy())
    .await
    .unwrap();
  assert!(found.is_none());
  database.close().await;
}

#[tokio::test]
async fn session_older_than_max_lifetime_is_not_valid() {
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
    database.revoke(id).await.unwrap();
  }

  let Database::SQLite(pool) = &database else {
    unreachable!()
  };
  for id in &ids[..2] {
    sqlx::query("UPDATE admin_sessions SET revoked_at = ? WHERE id = ?")
      .bind(old_revoked)
      .bind(id.to_string())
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let Database::SQLite(pool) = &database else {
    unreachable!()
  };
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  let now = Utc::now();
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
  let (_directory, database) = setup().await;
  database.delete_expired(&policy()).await.unwrap();
  database.close().await;
}
