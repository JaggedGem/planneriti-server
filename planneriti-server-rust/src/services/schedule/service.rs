use std::{
  collections::{BTreeMap, HashMap},
  time::Duration,
};

use axum_extra::headers::ETag;
use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, Utc};
use tokio::{sync::Mutex, time::Instant};

use crate::{
  db::{
    Database,
    models::schedule::ScheduleSyncStateRow,
    repositories::{date_override::DateOverrideRepository, default_schedule::ScheduleRepository},
  },
  domain::schedule::period::{DateOverride, OverrideMode, SchedulePeriod, ScheduleSyncState},
  http::dto::schedule::{ByDateResponse, OverrideResponse},
  integrations::ceiti::{CeitiClient, error::CeitiError, mapper},
  services::schedule::{cache::ScheduleCache, error::ScheduleServiceResult},
};

pub struct ScheduleService {
  ceiti_client: CeitiClient,
  db: Database,
  schedule_expiry_ms: u64,
  cache: ScheduleCache,
  refresh: Mutex<Option<Instant>>,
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
    schedule_expiry_ms: u64,
    cache: ScheduleCache,
  ) -> Self {
    Self {
      ceiti_client,
      db,
      schedule_expiry_ms,
      cache,
      refresh: Mutex::new(None),
    }
  }

  fn is_expired(&self, last_checked_at: DateTime<Utc>) -> bool {
    i64::try_from(self.schedule_expiry_ms)
      .ok()
      .and_then(TimeDelta::try_milliseconds)
      .is_none_or(|expiry| Utc::now() - last_checked_at >= expiry)
  }

  async fn remember_schedule(
    &self,
    schedule: Vec<SchedulePeriod>,
    state: ScheduleSyncState,
  ) -> ScheduleResult<Vec<SchedulePeriod>> {
    let etag = self
      .cache
      .insert_default(schedule.clone(), state)
      .await
      .inspect_err(|error| tracing::warn!(%error, "Default schedule could not be cached"))
      .ok();
    ScheduleResult {
      data: schedule,
      etag,
    }
  }

  pub async fn get_default_schedule(
    &self,
  ) -> ScheduleServiceResult<ScheduleResult<Vec<SchedulePeriod>>> {
    let cached = self.cache.get_default().await;
    if let Some(cached) = &cached
      && !self.is_expired(cached.sync_state.last_checked_at)
    {
      return Ok(cached.result());
    }

    let mut refresh = match (self.refresh.try_lock(), cached.as_ref()) {
      (Ok(refresh), _) => refresh,
      (Err(_), Some(cached)) => return Ok(cached.result()),
      (Err(_), None) => self.refresh.lock().await,
    };
    let cached = self.cache.get_default().await;
    if let Some(cached) = &cached
      && (!self.is_expired(cached.sync_state.last_checked_at)
        || refresh.is_some_and(|retry_at| Instant::now() < retry_at))
    {
      return Ok(cached.result());
    }

    let stored = match self.db.get_default_schedule_snapshot().await {
      Ok(snapshot) => snapshot,
      Err(error) => {
        if let Some(cached) = &cached {
          *refresh = Some(Instant::now() + Duration::from_secs(10));
          tracing::warn!(%error, "Could not read the persisted schedule; serving the last known schedule");
          return Ok(cached.result());
        }
        return Err(error.into());
      }
    };

    if let Some((state, periods)) = &stored
      && !periods.is_empty()
      && !self.is_expired(state.last_checked_at)
    {
      return Ok(self.remember_schedule(periods.clone(), state.clone()).await);
    }

    if refresh.is_some_and(|retry_at| Instant::now() < retry_at) {
      return Err(CeitiError::RefreshDeferred.into());
    }

    // Set the retry window before contacting CEITI so cancellation also backs off.
    *refresh = Some(Instant::now() + Duration::from_secs(10));
    match self.refresh_schedule(stored.as_ref()).await {
      Ok((state, periods)) => {
        *refresh = None;
        Ok(self.remember_schedule(periods, state).await)
      }

      Err(error) => {
        *refresh = Some(Instant::now() + Duration::from_secs(10));
        if let Some((state, periods)) = stored
          && !periods.is_empty()
        {
          tracing::warn!(%error, "Could not refresh the default schedule; serving the last stored schedule");
          return Ok(self.remember_schedule(periods, state).await);
        }
        if let Some(cached) = cached {
          tracing::warn!(%error, "Could not refresh the default schedule; serving the last known schedule");
          return Ok(cached.result());
        }
        Err(error)
      }
    }
  }

  async fn refresh_schedule(
    &self,
    stored: Option<&(ScheduleSyncState, Vec<SchedulePeriod>)>,
  ) -> ScheduleServiceResult<(ScheduleSyncState, Vec<SchedulePeriod>)> {
    let checked_at = Utc::now();
    let response = self.ceiti_client.get_default_schedule().await?;
    let incoming = ScheduleSyncState {
      import_id: response.import_id.clone(),
      published_at: response.published_at,
      last_checked_at: checked_at,
    };
    let mut periods = mapper::try_into_domain(response)?;
    if periods.is_empty() {
      return Err(CeitiError::EmptySchedule.into());
    }
    if let Some((state, stored_periods)) = stored
      && (incoming.published_at < state.published_at
        || (incoming.published_at == state.published_at && incoming.import_id == state.import_id))
    {
      if self.db.touch_matching_sync_state(state, checked_at).await? {
        let mut state = state.clone();
        state.last_checked_at = state.last_checked_at.max(checked_at);
        return Ok((state, stored_periods.clone()));
      }
    } else if self
      .db
      .update_default_schedule(&ScheduleSyncStateRow::from(&incoming), &periods)
      .await?
    {
      periods.sort_unstable_by_key(|period| period.id.0);
      return Ok((incoming, periods));
    }

    // A different replica published a schedule while this refresh was in flight.
    self
      .db
      .get_default_schedule_snapshot()
      .await?
      .ok_or_else(|| crate::db::DatabaseError::NoPeriods.into())
  }

  pub(crate) async fn get_schedule_for_dates(
    &self,
    start: NaiveDate,
    end: NaiveDate,
  ) -> ScheduleServiceResult<Vec<ByDateResponse>> {
    let default_periods = self.get_default_schedule().await?.data;
    let overrides: HashMap<_, _> = self
      .db
      .find_active_between(start, end, true)
      .await?
      .into_iter()
      .map(|day| (day.date, day))
      .collect();

    Ok(
      start
        .iter_days()
        .take_while(|date| *date <= end)
        .map(|date| {
          let override_ = overrides.get(&date);
          ByDateResponse {
            date,
            weekday: date.weekday(),
            periods: effective_periods(date, &default_periods, &overrides),
            override_: override_.map(|day| OverrideResponse {
              id: day.id.0,
              mode: day.mode.clone(),
              reason: day.reason.clone(),
              source: day.source.clone(),
            }),
          }
        })
        .collect(),
    )
  }
}

fn effective_periods(
  date: NaiveDate,
  defaults: &[SchedulePeriod],
  overrides: &HashMap<NaiveDate, DateOverride>,
) -> Vec<SchedulePeriod> {
  let mut chain = Vec::<&DateOverride>::new();
  let mut source_date = date;
  while let Some(day) = overrides.get(&source_date) {
    if chain.len() >= 32 || chain.iter().any(|previous| previous.date == day.date) {
      break;
    }
    chain.push(day);
    if matches!(day.mode, OverrideMode::Empty) {
      break;
    }
    let Some(recovery_date) = day.recover_from_date else {
      break;
    };
    source_date = recovery_date;
  }

  if chain.is_empty() {
    return defaults.to_vec();
  }

  let mut periods: BTreeMap<_, _> = defaults
    .iter()
    .map(|period| (period.id.0, period))
    .collect();
  for day in chain.into_iter().rev() {
    match day.mode {
      OverrideMode::Empty => {
        periods.clear();
        continue;
      }
      OverrideMode::Replace if day.recover_from_date.is_none() && day.replace_weekday.is_none() => {
        periods.clear();
      }
      _ => {}
    }
    periods.extend(day.periods.iter().map(|period| (period.id.0, period)));
    // Recovery copies the source schedule before its date-specific removals.
    if day.date == date {
      for id in &day.removals {
        periods.remove(&id.0);
      }
    }
  }
  periods.into_values().cloned().collect()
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
  use crate::services::schedule::ScheduleServiceError;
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
        trusted_proxy_ips: Vec::new(),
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
      quorum: Default::default(),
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
      config.schedule_expiry_ms,
      cache.clone(),
    )
  }

  #[tokio::test]
  async fn expiry_uses_the_configured_window() {
    let (base_config, database, _pg) = state(1_000).await;
    let service = ScheduleService::new(
      CeitiClient::new().unwrap(),
      database.clone(),
      base_config.schedule_expiry_ms,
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
      CeitiClient::new().unwrap(),
      database.clone(),
      config.schedule_expiry_ms,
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
