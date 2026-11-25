use chrono::{DateTime, TimeDelta, Utc};

use crate::{
  config::Config,
  db::{
    Database, models::schedule::ScheduleSyncStateRow,
    repositories::schedule_repository::ScheduleRepository,
  },
  domain::{error::DomainResult, schedule::period::SchedulePeriod},
  integrations::ceiti::{CeitiClient, mapper},
  services::schedule::error::{ScheduleServiceError, ScheduleServiceResult},
};

pub struct ScheduleService {
  ceiti_client: CeitiClient,
  db: Database,
  config: Config,
}

impl ScheduleService {
  pub fn new(ceiti_client: CeitiClient, db: Database, config: Config) -> Self {
    Self {
      ceiti_client,
      db,
      config,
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
  ) -> ScheduleServiceResult<()> {
    self
      .db
      .update_default_schedule(
        &ScheduleSyncStateRow {
          import_id: import_id.to_owned(),
          published_at: *published_at,
          last_checked_at: Utc::now(),
        },
        periods,
      )
      .await?;

    Ok(())
  }

  async fn get_cached_schedule(&self) -> ScheduleServiceResult<Vec<SchedulePeriod>> {
    let rows = self.db.get_default_schedule().await?;

    let schedule = rows
      .into_iter()
      .map(SchedulePeriod::try_from)
      .collect::<DomainResult<Vec<_>>>()?;

    Ok(schedule)
  }

  pub async fn get_default_schedule(&self) -> ScheduleServiceResult<Vec<SchedulePeriod>> {
    let sync_state = self.db.get_sync_state().await?;

    let schedule: Vec<SchedulePeriod> = match &sync_state {
      Some(row) if !self.is_expired(row.last_checked_at) => self
        .db
        .get_default_schedule()
        .await?
        .into_iter()
        .map(SchedulePeriod::try_from)
        .collect::<DomainResult<Vec<_>>>()?,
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

                match self.get_cached_schedule().await? {
                  schedule if !schedule.is_empty() => return Ok(schedule),
                  _ => return Err(ScheduleServiceError::Domain(err)),
                }
              }
            };
            let should_sync = match &sync_state {
              Some(row) => {
                new_published_at > row.published_at
                  || (new_published_at == row.published_at && new_import_id != row.import_id)
              }
              None => true,
            };

            if should_sync {
              self
                .sync(&new_import_id, &new_published_at, &periods)
                .await?;
            } else {
              self.db.touch_sync_state(Utc::now()).await?;
              return Ok(
                self
                  .db
                  .get_default_schedule()
                  .await?
                  .into_iter()
                  .map(SchedulePeriod::try_from)
                  .collect::<DomainResult<Vec<_>>>()?,
              );
            }

            periods
          }

          Err(err) => {
            tracing::warn!(
              error = ?err,
              "CEITI API request failed; checking for a cached schedule"
            );

            match self.get_cached_schedule().await? {
              schedule if !schedule.is_empty() => schedule,
              _ => return Err(ScheduleServiceError::Ceiti(err)),
            }
          }
        }
      }
    };

    Ok(schedule)
  }
}

#[cfg(test)]
mod tests {
  use chrono::{NaiveTime, TimeDelta, Utc};
  use pretty_assertions::assert_eq;
  use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
  };

  use super::*;
  use crate::{
    config::{Config, DatabaseConfig, HttpConfig, PoolConfig, SecurityConfig, ServerConfig},
    db::repositories::schedule_repository::ScheduleRepository,
    domain::error::DomainError,
  };

  fn config(expiry_ms: u64) -> Config {
    Config {
      production: false,
      security: SecurityConfig {
        api_key: "test-api-key-with-at-least-32-characters".into(),
      },
      database: DatabaseConfig::Sqlite {
        path: ":memory:".into(),
        pool: PoolConfig {
          max_connections: 1,
          ..Default::default()
        },
      },
      server: ServerConfig {
        host: "127.0.0.1".parse().unwrap(),
        port: 3000,
      },
      http: HttpConfig {
        allowed_hosts: vec!["localhost".into()],
        allowed_origins: vec![],
        request_timeout_secs: 1,
        max_body_bytes: 1024,
      },
      schedule_expiry_ms: expiry_ms,
    }
  }

  async fn state(expiry_ms: u64) -> (Config, Database) {
    let config = config(expiry_ms);
    let database = Database::connect(&config.database, true).await.unwrap();
    database.migrate().await.unwrap();
    (config, database)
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

  fn service(config: &Config, database: &Database, base_url: impl Into<String>) -> ScheduleService {
    ScheduleService::new(
      CeitiClient::with_base_url(base_url),
      database.clone(),
      config.clone(),
    )
  }

  #[tokio::test]
  async fn expiry_uses_the_configured_window() {
    let (base_config, database) = state(1_000).await;
    let service = ScheduleService::new(CeitiClient::new(), database.clone(), base_config);
    let now = Utc::now();

    assert!(!service.is_expired(now));
    assert!(!service.is_expired(now - TimeDelta::milliseconds(999)));
    assert!(service.is_expired(now - TimeDelta::milliseconds(1_000)));
    assert!(service.is_expired(now - TimeDelta::seconds(1)));

    let mut config = config(1_000);
    config.schedule_expiry_ms = u64::MAX;
    let service = ScheduleService::new(CeitiClient::new(), database.clone(), config);
    assert!(service.is_expired(now));
    database.close().await;
  }

  #[tokio::test]
  async fn fresh_cache_avoids_the_network() {
    let (config, database) = state(60_000).await;
    let expected = vec![period(0, (8, 0), (9, 20))];
    store_schedule(&database, "cached", Utc::now(), Utc::now(), &expected).await;

    let service = service(&config, &database, refused_base_url().await);
    let schedule = service.get_default_schedule().await.unwrap();
    assert_eq!(schedule.len(), 1);
    assert_eq!(schedule[0].id.0, 0);
    assert_eq!(schedule[0].start_time, expected[0].start_time);
    database.close().await;
  }

  #[tokio::test]
  async fn empty_sync_state_fetches_and_persists_the_schedule() {
    let (config, database) = state(60_000).await;
    let published_at = Utc::now();
    let body = ceiti_body(
      "new",
      &published_at.to_rfc3339(),
      &[(1, "08:00", "09:20"), (2, "09:30", "10:50")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;

    let schedule = service(&config, &database, base_url)
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(
      schedule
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
      stored.iter().map(|row| row.number).collect::<Vec<_>>(),
      [0, 1]
    );
    database.close().await;
  }

  #[tokio::test]
  async fn unchanged_import_touches_state_without_rewriting_periods() {
    let (config, database) = state(1_000).await;
    let published_at = Utc::now() - TimeDelta::hours(1);
    let stale = Utc::now() - TimeDelta::seconds(10);
    let cached = vec![period(0, (8, 0), (9, 20))];
    store_schedule(&database, "same", published_at, stale, &cached).await;

    let body = ceiti_body(
      "same",
      &published_at.to_rfc3339(),
      &[(1, "10:00", "11:20"), (2, "12:00", "13:20")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;

    let schedule = service(&config, &database, base_url)
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(schedule.len(), 1);
    assert_eq!(schedule[0].start_time, cached[0].start_time);
    assert_eq!(database.get_default_schedule().await.unwrap().len(), 1);
    let sync_state = database.get_sync_state().await.unwrap().unwrap();
    assert!(sync_state.last_checked_at > stale);
    database.close().await;
  }

  #[tokio::test]
  async fn newer_publish_replaces_the_cached_schedule() {
    let (config, database) = state(1_000).await;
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

    let new_published = Utc::now() - TimeDelta::hours(1);
    let body = ceiti_body(
      "new",
      &new_published.to_rfc3339(),
      &[(1, "10:00", "11:20"), (2, "12:00", "13:20")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;

    let schedule = service(&config, &database, base_url)
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(schedule.len(), 2);
    let sync_state = database.get_sync_state().await.unwrap().unwrap();
    assert_eq!(sync_state.import_id, "new");
    assert_eq!(sync_state.published_at, new_published);
    assert_eq!(database.get_default_schedule().await.unwrap().len(), 2);
    database.close().await;
  }

  #[tokio::test]
  async fn expired_cache_falls_back_when_the_request_fails() {
    let (config, database) = state(1_000).await;
    let cached = vec![period(0, (8, 0), (9, 20))];
    store_schedule(
      &database,
      "cached",
      Utc::now() - TimeDelta::hours(1),
      Utc::now() - TimeDelta::seconds(10),
      &cached,
    )
    .await;

    let schedule = service(&config, &database, refused_base_url().await)
      .get_default_schedule()
      .await
      .unwrap();
    assert_eq!(schedule.len(), 1);
    assert_eq!(schedule[0].start_time, cached[0].start_time);
    database.close().await;
  }

  #[tokio::test]
  async fn missing_cache_returns_upstream_errors() {
    let (config, database) = state(1_000).await;
    let service = service(&config, &database, refused_base_url().await);
    assert!(matches!(
      service.get_default_schedule().await,
      Err(ScheduleServiceError::Ceiti(_))
    ));
    database.close().await;
  }

  #[tokio::test]
  async fn invalid_upstream_payload_falls_back_to_a_cached_schedule() {
    let (config, database) = state(1_000).await;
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
    let schedule = service(&config, &database, base_url)
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(schedule.len(), 1);
    assert_eq!(schedule[0].start_time, cached[0].start_time);
    database.close().await;
  }

  #[tokio::test]
  async fn invalid_upstream_payload_without_cache_returns_a_domain_error() {
    let (config, database) = state(1_000).await;
    let body = ceiti_body(
      "invalid",
      &Utc::now().to_rfc3339(),
      &[(0, "08:00", "09:20")],
    );
    let (base_url, server) = serve_once("200 OK", body).await;

    let error = service(&config, &database, base_url)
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
    let (config, database) = state(60_000).await;
    let now = Utc::now();
    sqlx::query(
      "INSERT INTO default_schedule (id, import_id, published_at, last_checked_at)
       VALUES (1, 'cached', ?, ?)",
    )
    .bind(now)
    .bind(now)
    .execute(match &database {
      Database::SQLite(pool) => pool,
      Database::Postgres(_) => unreachable!(),
    })
    .await
    .unwrap();
    sqlx::query(
      "INSERT INTO schedule_periods (schedule_id, number, start_time, end_time)
       VALUES (1, 70000, '08:00:00', '09:20:00')",
    )
    .execute(match &database {
      Database::SQLite(pool) => pool,
      Database::Postgres(_) => unreachable!(),
    })
    .await
    .unwrap();

    let error = service(&config, &database, refused_base_url().await)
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
