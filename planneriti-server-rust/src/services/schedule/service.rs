use axum_extra::headers::ETag;
use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc};

use crate::{
  config::Config,
  db::{
    Database,
    models::schedule::ScheduleSyncStateRow,
    repositories::{default_schedule::ScheduleRepository, schedule::DateOverrideRepository},
  },
  domain::schedule::period::{SchedulePeriod, ScheduleSyncState},
  http::dto::schedule::{ByDateResponse, OverrideResponse},
  integrations::ceiti::{CeitiClient, mapper},
  services::schedule::{
    cache::{CachedDate, ScheduleCache},
    error::{ScheduleServiceError, ScheduleServiceResult},
  },
};

pub struct ScheduleService {
  ceiti_client: CeitiClient,
  db: Database,
  config: Config,
  cache: ScheduleCache,
}

#[derive(Debug)]
pub struct ScheduleResult<T> {
  pub data: T,
  pub etag: Option<ETag>,
}

impl ScheduleService {
  pub fn new(
    ceiti_client: CeitiClient,
    db: Database,
    config: Config,
    cache: ScheduleCache,
  ) -> Self {
    Self {
      ceiti_client,
      db,
      config,
      cache,
    }
  }

  fn is_expired(&self, last_checked_at: DateTime<Utc>) -> bool {
    let Ok(expiry_ms) = i64::try_from(self.config.schedule_expiry_ms) else {
      return true;
    };
    Utc::now() - last_checked_at >= TimeDelta::milliseconds(expiry_ms)
  }

  async fn sync(
    &self,
    import_id: &str,
    published_at: &DateTime<Utc>,
    periods: &[SchedulePeriod],
  ) -> ScheduleServiceResult<Option<ETag>> {
    let state = ScheduleSyncState {
      import_id: import_id.to_owned(),
      published_at: *published_at,
      last_checked_at: Utc::now(),
    };

    self
      .db
      .update_default_schedule(&ScheduleSyncStateRow::from(&state), periods)
      .await?;

    let etag = match self.cache.insert_default(periods.to_vec(), state).await {
      Ok(etag) => Some(etag),
      Err(error) => {
        tracing::warn!(
          error = ?error,
          "Default schedule could not be cached"
        );

        None
      }
    };

    Ok(etag)
  }

  async fn get_cached_schedule(
    &self,
  ) -> ScheduleServiceResult<ScheduleResult<Vec<SchedulePeriod>>> {
    if let Some(cached) = self.cache.get_default().await {
      return Ok(ScheduleResult {
        data: cached.schedule.clone(),
        etag: Some(cached.etag.clone()),
      });
    }

    let schedule = self.db.get_default_schedule().await?;

    let etag = match self.db.get_sync_state().await? {
      Some(sync_state) => match self
        .cache
        .insert_default(schedule.clone(), sync_state)
        .await
      {
        Ok(etag) => Some(etag),
        Err(error) => {
          tracing::warn!(
            error = ?error,
            "Default schedule could not be cached"
          );

          None
        }
      },
      None => None,
    };

    Ok(ScheduleResult {
      data: schedule,
      etag,
    })
  }

  pub async fn get_default_schedule(
    &self,
  ) -> ScheduleServiceResult<ScheduleResult<Vec<SchedulePeriod>>> {
    let cached = self.cache.get_default().await;

    let sync_state: Option<ScheduleSyncState> = match &cached {
      Some(val) => Some(val.sync_state.clone()),
      None => self.db.get_sync_state().await?,
    };

    let schedule: ScheduleResult<Vec<SchedulePeriod>> = match sync_state {
      Some(state) if !self.is_expired(state.last_checked_at) => match cached {
        Some(val) => ScheduleResult {
          data: val.schedule.clone(),
          etag: Some(val.etag.clone()),
        },
        None => {
          let schedule = self.db.get_default_schedule().await?;

          match self.cache.insert_default(schedule.clone(), state).await {
            Ok(val) => ScheduleResult {
              data: schedule,
              etag: Some(val),
            },
            Err(error) => {
              tracing::warn!(
                error = ?error,
                "Default schedule could not be cached"
              );

              ScheduleResult {
                data: schedule,
                etag: None,
              }
            }
          }
        }
      },
      _ => {
        let res = self.ceiti_client.get_default_schedule().await;

        match res {
          Ok(res) => {
            let new_import_id = res.import_id.clone();
            let new_published_at = res.published_at;

            let periods = match mapper::try_into_domain(res) {
              Ok(periods) => periods,
              Err(err) => {
                tracing::warn!(
                  error = ?err,
                  "CEITI API response could not be converted; checking for a cached schedule"
                );

                let cached = self.get_cached_schedule().await?;

                if cached.data.is_empty() {
                  return Err(ScheduleServiceError::Domain(err));
                }

                return Ok(cached);
              }
            };

            let should_sync = match &sync_state {
              Some(state) => {
                new_published_at > state.published_at
                  || (new_published_at == state.published_at && new_import_id != state.import_id)
              }
              None => true,
            };

            if should_sync {
              let etag = self
                .sync(&new_import_id, &new_published_at, &periods)
                .await?;

              ScheduleResult {
                data: periods,
                etag,
              }
            } else {
              let Some(mut state) = sync_state else {
                unreachable!("a sync state exists whenever the upstream import is unchanged")
              };

              let now = Utc::now();

              self.db.touch_sync_state(now).await?;
              state.last_checked_at = now;

              let current = match cached {
                Some(val) => val.schedule.clone(),
                None => self.db.get_default_schedule().await?,
              };

              let etag = match self.cache.insert_default(current.clone(), state).await {
                Ok(val) => Some(val),
                Err(error) => {
                  tracing::warn!(
                    error = ?error,
                    "Default schedule could not be cached"
                  );

                  None
                }
              };

              ScheduleResult {
                data: current,
                etag,
              }
            }
          }

          Err(err) => {
            tracing::warn!(
              error = ?err,
              "CEITI API request failed; checking for a cached schedule"
            );

            let cached = self.get_cached_schedule().await?;

            if cached.data.is_empty() {
              return Err(ScheduleServiceError::Ceiti(err));
            }

            cached
          }
        }
      }
    };

    Ok(schedule)
  }

  pub async fn get_schedule_by_date_with_periods(
    &self,
    date: NaiveDate,
    mut periods: Vec<SchedulePeriod>,
  ) -> ScheduleServiceResult<CachedDate> {
    if let Some(res) = self.cache.get_base(date).await {
      return Ok(CachedDate {
        response: res.schedule.clone(),
        etag: Some(res.etag.clone()),
      });
    }

    let override_ = match self.db.find_by_date(date).await {
      Ok(val) => val,
      Err(error) => return Err(error.into()),
    };

    match override_ {
      Some(val) if val.is_active => {
        let override_ = OverrideResponse {
          id: val.id.0,
          mode: val.mode,
          reason: val.reason,
          source: val.source,
        };

        periods.retain(|period| !val.removals.iter().any(|removed| removed.0 == period.id.0));

        for period in periods.iter_mut() {
          if let Some(override_period) = val
            .periods
            .iter()
            .find(|override_period| override_period.id.0 == period.id.0)
          {
            *period = override_period.clone();
          }
        }

        let response = ByDateResponse {
          date,
          override_: Some(override_),
          periods,
          weekday: date.weekday(),
        };

        let etag = match self.cache.insert_base(date, response.clone()).await {
          Ok(val) => Some(val),
          Err(error) => {
            tracing::warn!(
              error = ?error,
              "Response could not be cached"
            );

            None
          }
        };

        Ok(CachedDate { response, etag })
      }
      _ => {
        let response = ByDateResponse {
          date,
          weekday: date.weekday(),
          periods,
          override_: None,
        };

        let etag = match self.cache.insert_base(date, response.clone()).await {
          Ok(val) => Some(val),
          Err(error) => {
            tracing::warn!(
              error = ?error,
              "Response could not be cached"
            );

            None
          }
        };

        Ok(CachedDate { response, etag })
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use pgtemp::PgTempDB;
  use std::{
    num::NonZeroU32,
    sync::atomic::{AtomicU32, Ordering},
  };

  use chrono::{Duration, NaiveTime, SubsecRound, TimeDelta, Utc};
  use pretty_assertions::assert_eq;
  use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
  };

  use super::*;
  use crate::{
    common::{create_database_from_pg, postgres_config_from_pg},
    config::{
      AdminAuthConfig, AdminConfig, AdminSessionConfig, AdminSessionRateLimit, Config,
      DatabaseConfig, HttpConfig, PoolConfig, PostgresTls, RateLimit, RateLimitPolicy,
      SecurityConfig, ServerConfig,
    },
    db::repositories::default_schedule::ScheduleRepository,
    domain::error::DomainError,
  };

  static DATABASE_COUNTER: AtomicU32 = AtomicU32::new(0);

  fn config(expiry_ms: u64) -> Config {
    Config {
      production: false,
      security: SecurityConfig {
        api_key: "test-api-key-with-at-least-32-characters".into(),
      },
      database: DatabaseConfig {
        host: "127.0.0.1".into(),
        port: 0,
        name: "placeholder".into(),
        user: "placeholder".into(),
        password: "placeholder".into(),
        tls: PostgresTls::Disable,
        root_cert: None,
        pool: PoolConfig {
          max_connections: 1,
          acquire_timeout_secs: 1,
          statement_timeout_secs: 1,
          ..Default::default()
        },
      },
      server: ServerConfig {
        host: "127.0.0.1".parse().unwrap(),
        port: 3000,
      },
      http: HttpConfig {
        allowed_hosts: vec!["localhost".into()],
        frontend_origin: None,
        request_timeout_secs: 1,
        max_body_bytes: 1024,
        rate_limits: RateLimitPolicy {
          general: RateLimit {
            burst: NonZeroU32::try_from(60).unwrap(),
            replenish: Duration::seconds(1),
          },
          admin_auth: RateLimit {
            burst: NonZeroU32::try_from(5).unwrap(),
            replenish: Duration::seconds(12),
          },
          admin_session: AdminSessionRateLimit {
            ip: RateLimit {
              burst: NonZeroU32::new(30).unwrap(),
              replenish: Duration::seconds(2),
            },

            session_id: RateLimit {
              burst: NonZeroU32::new(15).unwrap(),
              replenish: Duration::seconds(4),
            },
          },

          expensive: RateLimit {
            burst: NonZeroU32::try_from(5).unwrap(),
            replenish: Duration::seconds(12),
          },
        },
      },
      schedule_expiry_ms: expiry_ms,
      admin: AdminConfig {
        auth: AdminAuthConfig {
          username: "admin".into(),
          password_hash: "test-password-hash".into(),
        },
        session: AdminSessionConfig {
          idle_timeout: Duration::minutes(30),
          max_lifetime: Duration::hours(8),
          retention: Duration::days(30),
          last_used_update_interval: Duration::minutes(5),
          max_active_sessions: 3,
        },
      },
      cleanup_retry_interval: Duration::minutes(5),
    }
  }

  /// Connects to a fresh database and runs the migrations.
  async fn state(expiry_ms: u64) -> (Config, Database, PgTempDB) {
    let mut config = config(expiry_ms);
    let id = DATABASE_COUNTER.fetch_add(1, Ordering::Relaxed);

    let pg = PgTempDB::async_new().await;
    let db_config = postgres_config_from_pg(&pg, "postgres");
    config.database = db_config;
    config.database.name = format!("planneriti_test_{}_{}", std::process::id(), id);

    create_database_from_pg(&pg, &config.database).await;
    let database = Database::connect(&config.database).await.unwrap();
    database.migrate().await.unwrap();
    (config, database, pg)
  }

  fn period(id: u16, start: (u32, u32), end: (u32, u32)) -> SchedulePeriod {
    SchedulePeriod::new(
      id,
      NaiveTime::from_hms_opt(start.0, start.1, 0).unwrap(),
      NaiveTime::from_hms_opt(end.0, end.1, 0).unwrap(),
    )
    .unwrap()
  }

  async fn store_schedule(
    database: &Database,
    import_id: &str,
    published_at: chrono::DateTime<Utc>,
    last_checked_at: chrono::DateTime<Utc>,
    periods: &[SchedulePeriod],
  ) {
    database
      .update_default_schedule(
        &ScheduleSyncStateRow {
          import_id: import_id.into(),
          published_at,
          last_checked_at,
        },
        periods,
      )
      .await
      .unwrap();
  }

  async fn serve_once(status: &'static str, body: String) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
      let (mut socket, _) = listener.accept().await.unwrap();
      let mut request = [0_u8; 4096];
      let _ = socket.read(&mut request).await.unwrap();
      let response = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
      );
      socket.write_all(response.as_bytes()).await.unwrap();
      socket.shutdown().await.unwrap();
    });
    (format!("http://{address}"), handle)
  }

  fn ceiti_body(import_id: &str, published_at: &str, periods: &[(u16, &str, &str)]) -> String {
    let periods = periods
      .iter()
      .map(|(number, start, end)| {
        format!(r#"{{"number":{number},"startTime":"{start}","endTime":"{end}"}}"#)
      })
      .collect::<Vec<_>>()
      .join(",");
    format!(
      r#"{{"result":{{"data":{{"json":{{"importId":"{import_id}","publishedAt":"{published_at}","periods":[{periods}]}}}}}}}}"#
    )
  }

  async fn refused_base_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{address}")
  }

  fn service(
    config: &Config,
    database: &Database,
    base_url: impl Into<String>,
    cache: &ScheduleCache,
  ) -> ScheduleService {
    ScheduleService::new(
      CeitiClient::with_base_url(base_url),
      database.clone(),
      config.clone(),
      cache.clone(),
    )
  }

  #[tokio::test]
  async fn expiry_uses_the_configured_window() {
    let (base_config, database, _pg) = state(1_000).await;
    let service = ScheduleService::new(
      CeitiClient::new(),
      database.clone(),
      base_config,
      ScheduleCache::new(),
    );
    let now = Utc::now();

    assert!(!service.is_expired(now));
    assert!(!service.is_expired(now - TimeDelta::milliseconds(900)));
    assert!(service.is_expired(now - TimeDelta::milliseconds(1_000)));
    assert!(service.is_expired(now - TimeDelta::seconds(1)));

    let mut config = config(1_000);
    config.schedule_expiry_ms = u64::MAX;
    let service = ScheduleService::new(
      CeitiClient::new(),
      database.clone(),
      config,
      ScheduleCache::new(),
    );
    assert!(service.is_expired(now));
    database.close().await;
  }

  #[tokio::test]
  async fn fresh_cache_avoids_the_network() {
    let (config, database, _pg) = state(60_000).await;
    let expected = vec![period(0, (8, 0), (9, 20))];
    store_schedule(&database, "cached", Utc::now(), Utc::now(), &expected).await;

    let service = service(
      &config,
      &database,
      refused_base_url().await,
      &ScheduleCache::new(),
    );
    let schedule = service.get_default_schedule().await.unwrap();
    assert_eq!(schedule.data.len(), 1);
    assert_eq!(schedule.data[0].id.0, 0);
    assert_eq!(schedule.data[0].start_time, expected[0].start_time);
    assert!(schedule.etag.is_some());

    database.close().await;
    let cached = service.get_default_schedule().await.unwrap();
    assert_eq!(cached.data[0].start_time, expected[0].start_time);
    assert_eq!(cached.etag, schedule.etag);
  }

  #[tokio::test]
  async fn empty_sync_state_fetches_and_persists_the_schedule() {
    let (config, database, _pg) = state(60_000).await;
    let published_at = Utc::now().trunc_subsecs(6);
    let body = ceiti_body(
      "new",
      &published_at.to_rfc3339(),
      &[(1, "08:00", "09:20"), (2, "09:30", "10:50")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;

    let schedule = service(&config, &database, base_url, &ScheduleCache::new())
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(
      schedule
        .data
        .iter()
        .map(|period| period.id.0)
        .collect::<Vec<_>>(),
      [0, 1]
    );
    let sync_state = database.get_sync_state().await.unwrap().unwrap();
    assert_eq!(sync_state.import_id, "new");
    assert_eq!(sync_state.published_at, published_at);
    let stored = database.get_default_schedule().await.unwrap();
    assert_eq!(
      stored.iter().map(|row| row.id.0).collect::<Vec<_>>(),
      [0, 1]
    );
    database.close().await;
  }

  #[tokio::test]
  async fn unchanged_import_touches_state_without_rewriting_periods() {
    let (config, database, _pg) = state(1_000).await;
    let published_at = (Utc::now() - TimeDelta::hours(1)).trunc_subsecs(6);
    let stale = Utc::now() - TimeDelta::seconds(10);
    let cached = vec![period(0, (8, 0), (9, 20))];
    store_schedule(&database, "same", published_at, stale, &cached).await;

    let body = ceiti_body(
      "same",
      &published_at.to_rfc3339(),
      &[(1, "10:00", "11:20"), (2, "12:00", "13:20")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;

    let schedule = service(&config, &database, base_url, &ScheduleCache::new())
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(schedule.data.len(), 1);
    assert_eq!(schedule.data[0].start_time, cached[0].start_time);
    assert_eq!(database.get_default_schedule().await.unwrap().len(), 1);
    let sync_state = database.get_sync_state().await.unwrap().unwrap();
    assert!(sync_state.last_checked_at > stale);
    database.close().await;
  }

  #[tokio::test]
  async fn newer_publish_replaces_the_cached_schedule() {
    let (config, database, _pg) = state(1_000).await;
    let old_published = Utc::now() - TimeDelta::hours(2);
    let stale = Utc::now() - TimeDelta::seconds(10);
    store_schedule(
      &database,
      "old",
      old_published,
      stale,
      &[period(0, (8, 0), (9, 20))],
    )
    .await;

    let new_published = (Utc::now() - TimeDelta::hours(1)).trunc_subsecs(6);
    let body = ceiti_body(
      "new",
      &new_published.to_rfc3339(),
      &[(1, "10:00", "11:20"), (2, "12:00", "13:20")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;

    let schedule = service(&config, &database, base_url, &ScheduleCache::new())
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(schedule.data.len(), 2);
    let sync_state = database.get_sync_state().await.unwrap().unwrap();
    assert_eq!(sync_state.import_id, "new");
    assert_eq!(sync_state.published_at, new_published);
    assert_eq!(database.get_default_schedule().await.unwrap().len(), 2);
    database.close().await;
  }

  #[tokio::test]
  async fn same_publish_with_a_new_import_id_resyncs() {
    let (config, database, _pg) = state(1_000).await;
    let published_at = (Utc::now() - TimeDelta::hours(1)).trunc_subsecs(6);
    store_schedule(
      &database,
      "old",
      published_at,
      Utc::now() - TimeDelta::seconds(10),
      &[period(0, (8, 0), (9, 20))],
    )
    .await;

    let body = ceiti_body("new", &published_at.to_rfc3339(), &[(1, "10:00", "11:20")]);
    let (base_url, server) = serve_once("200 OK", body).await;

    let schedule = service(&config, &database, base_url, &ScheduleCache::new())
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(schedule.data.len(), 1);
    assert_eq!(
      schedule.data[0].start_time,
      NaiveTime::from_hms_opt(10, 0, 0).unwrap()
    );
    let sync_state = database.get_sync_state().await.unwrap().unwrap();
    assert_eq!(sync_state.import_id, "new");
    assert_eq!(sync_state.published_at, published_at);
    assert_eq!(database.get_default_schedule().await.unwrap().len(), 1);
    database.close().await;
  }

  #[tokio::test]
  async fn expired_cache_falls_back_when_the_request_fails() {
    let (config, database, _pg) = state(1_000).await;
    let cached = vec![period(0, (8, 0), (9, 20))];
    store_schedule(
      &database,
      "cached",
      Utc::now() - TimeDelta::hours(1),
      Utc::now() - TimeDelta::seconds(10),
      &cached,
    )
    .await;

    let schedule = service(
      &config,
      &database,
      refused_base_url().await,
      &ScheduleCache::new(),
    )
    .get_default_schedule()
    .await
    .unwrap();
    assert_eq!(schedule.data.len(), 1);
    assert_eq!(schedule.data[0].start_time, cached[0].start_time);
    database.close().await;
  }

  #[tokio::test]
  async fn an_older_upstream_import_keeps_the_in_memory_schedule_and_refreshes_its_check_time() {
    let (config, database, _pg) = state(1_000).await;
    let cache = ScheduleCache::new();
    let existing = ScheduleSyncState {
      import_id: "current".into(),
      published_at: (Utc::now() - TimeDelta::hours(1)).trunc_subsecs(6),
      last_checked_at: (Utc::now() - TimeDelta::seconds(10)).trunc_subsecs(6),
    };
    let periods = vec![period(0, (8, 0), (9, 20))];
    store_schedule(
      &database,
      &existing.import_id,
      existing.published_at,
      existing.last_checked_at,
      &periods,
    )
    .await;
    let etag = cache
      .insert_default(periods.clone(), existing.clone())
      .await
      .unwrap();
    let older = (existing.published_at - TimeDelta::hours(1)).to_rfc3339();
    let body = ceiti_body("older", &older, &[(1, "10:00", "11:20")]);
    let (base_url, server) = serve_once("200 OK", body).await;

    let result = service(&config, &database, base_url, &cache)
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(result.data[0].start_time, periods[0].start_time);
    assert_eq!(result.etag, Some(etag));
    let persisted = database.get_sync_state().await.unwrap().unwrap();
    assert_eq!(persisted.import_id, existing.import_id);
    assert_eq!(persisted.published_at, existing.published_at);
    assert!(persisted.last_checked_at > existing.last_checked_at);
    let cached = cache.get_default().await.unwrap();
    assert_eq!(cached.sync_state.import_id, existing.import_id);
    assert!(cached.sync_state.last_checked_at > existing.last_checked_at);
  }

  #[tokio::test]
  async fn stale_in_memory_schedule_remains_available_when_upstream_and_database_fail() {
    let (config, database, _pg) = state(1_000).await;
    let cache = ScheduleCache::new();
    let cached = vec![period(0, (8, 0), (9, 20))];
    let etag = cache
      .insert_default(
        cached.clone(),
        ScheduleSyncState {
          import_id: "cached".into(),
          published_at: Utc::now() - TimeDelta::hours(1),
          last_checked_at: Utc::now() - TimeDelta::seconds(10),
        },
      )
      .await
      .unwrap();
    let service = service(&config, &database, refused_base_url().await, &cache);
    database.close().await;

    let result = service.get_default_schedule().await.unwrap();
    assert_eq!(result.data.len(), 1);
    assert_eq!(result.data[0].start_time, cached[0].start_time);
    assert_eq!(result.etag, Some(etag));
  }

  #[tokio::test]
  async fn missing_cache_returns_upstream_errors() {
    let (config, database, _pg) = state(1_000).await;
    let service = service(
      &config,
      &database,
      refused_base_url().await,
      &ScheduleCache::new(),
    );
    assert!(matches!(
      service.get_default_schedule().await,
      Err(ScheduleServiceError::Ceiti(_))
    ));
    database.close().await;
  }

  #[tokio::test]
  async fn invalid_upstream_payload_falls_back_to_a_cached_schedule() {
    let (config, database, _pg) = state(1_000).await;
    let cached = vec![period(0, (8, 0), (9, 20))];
    store_schedule(
      &database,
      "cached",
      Utc::now() - TimeDelta::hours(1),
      Utc::now() - TimeDelta::seconds(10),
      &cached,
    )
    .await;

    let body = ceiti_body(
      "invalid",
      &Utc::now().to_rfc3339(),
      &[(0, "08:00", "09:20")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;
    let schedule = service(&config, &database, base_url, &ScheduleCache::new())
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(schedule.data.len(), 1);
    assert_eq!(schedule.data[0].start_time, cached[0].start_time);
    database.close().await;
  }

  #[tokio::test]
  async fn invalid_upstream_payload_without_cache_returns_a_domain_error() {
    let (config, database, _pg) = state(1_000).await;
    let body = ceiti_body(
      "invalid",
      &Utc::now().to_rfc3339(),
      &[(0, "08:00", "09:20")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;

    let error = service(&config, &database, base_url, &ScheduleCache::new())
      .get_default_schedule()
      .await
      .unwrap_err();
    server.await.unwrap();

    assert!(matches!(
      error,
      ScheduleServiceError::Domain(DomainError::InvalidPeriodNumber)
    ));
    database.close().await;
  }

  #[tokio::test]
  async fn corrupt_cached_rows_fail_domain_conversion() {
    let (config, database, _pg) = state(60_000).await;
    let now = Utc::now();
    sqlx::query(
      "INSERT INTO default_schedule (id, import_id, published_at, last_checked_at)
       VALUES (1, 'cached', $1, $2)",
    )
    .bind(now)
    .bind(now)
    .execute(&database.0)
    .await
    .unwrap();
    sqlx::query(
      "INSERT INTO schedule_periods (schedule_id, number, start_time, end_time)
       VALUES (1, 70000, '08:00:00', '09:20:00')",
    )
    .execute(&database.0)
    .await
    .unwrap();

    let error = service(
      &config,
      &database,
      refused_base_url().await,
      &ScheduleCache::new(),
    )
    .get_default_schedule()
    .await
    .unwrap_err();
    assert!(matches!(
      error,
      ScheduleServiceError::Domain(DomainError::InvalidPeriodNumber)
    ));
    database.close().await;
  }
}
