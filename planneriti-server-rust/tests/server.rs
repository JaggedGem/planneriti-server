mod common;

use pgtemp::PgTempDB;
use std::{io, time::Duration};

use anyhow::anyhow;
use axum::{Router, routing::get};
use planneriti_server_rust::{http::build_router, server::serve, shutdown};
use pretty_assertions::assert_eq;
use secrecy::ExposeSecret;
use tokio::{
  io::{AsyncReadExt, AsyncWriteExt},
  net::{TcpListener, TcpStream},
  sync::oneshot,
  time::timeout,
};

async fn response(mut stream: TcpStream, path: &str) -> io::Result<String> {
  stream
    .write_all(
      format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").as_bytes(),
    )
    .await?;
  let mut response = String::new();
  stream.read_to_string(&mut response).await?;
  Ok(response)
}

#[tokio::test]
async fn real_tcp_health_and_clean_shutdown() {
  let (state, _pg) = common::state().await;
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let (stop_tx, stop_rx) = oneshot::channel();
  let server = tokio::spawn(serve(
    listener,
    build_router(state.clone()),
    async {
      stop_rx.await?;
      Ok(())
    },
    Duration::from_secs(1),
  ));
  let result = timeout(
    Duration::from_secs(2),
    response(TcpStream::connect(address).await.unwrap(), "/"),
  )
  .await
  .unwrap()
  .unwrap();
  assert!(result.starts_with("HTTP/1.1 200"), "{result}");
  assert!(result.contains("PlannerITI API v3.0.0"));
  stop_tx.send(()).unwrap();
  timeout(Duration::from_secs(2), server)
    .await
    .unwrap()
    .unwrap()
    .unwrap();
  assert!(TcpStream::connect(address).await.is_err());
  shutdown::close_database(&state.database).await.unwrap();
  assert!(state.database.health_check().await.is_err());
}

#[tokio::test]
async fn incomplete_headers_have_a_transport_deadline() {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let (stop_tx, stop_rx) = oneshot::channel();
  let server = tokio::spawn(serve(
    listener,
    Router::new(),
    async {
      stop_rx.await?;
      Ok(())
    },
    Duration::from_secs(1),
  ));
  let mut stream = TcpStream::connect(address).await.unwrap();
  stream
    .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n")
    .await
    .unwrap();
  let mut response = String::new();
  let closed = timeout(Duration::from_secs(7), stream.read_to_string(&mut response))
    .await
    .expect("the connection should close after the header deadline");
  assert!(closed.is_err() || response.is_empty() || response.starts_with("HTTP/1.1 408"));
  stop_tx.send(()).unwrap();
  server.await.unwrap().unwrap();
}

#[tokio::test]
async fn shutdown_drains_a_request_that_is_already_running() {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let entered = std::sync::Arc::new(tokio::sync::Notify::new());
  let finish = std::sync::Arc::new(tokio::sync::Notify::new());
  let router = Router::new().route(
    "/active",
    get({
      let entered = entered.clone();
      let finish = finish.clone();
      move || {
        let entered = entered.clone();
        let finish = finish.clone();
        async move {
          entered.notify_one();
          finish.notified().await;
          "finished"
        }
      }
    }),
  );
  let (stop_tx, stop_rx) = oneshot::channel();
  let server = tokio::spawn(serve(
    listener,
    router,
    async {
      stop_rx.await?;
      Ok(())
    },
    Duration::from_secs(2),
  ));
  let client = tokio::spawn(response(
    TcpStream::connect(address).await.unwrap(),
    "/active",
  ));
  timeout(Duration::from_secs(2), entered.notified())
    .await
    .unwrap();
  stop_tx.send(()).unwrap();
  // The server can't finish until the active handler does.
  assert!(!server.is_finished());
  finish.notify_one();
  let response = timeout(Duration::from_secs(2), client)
    .await
    .unwrap()
    .unwrap()
    .unwrap();
  assert!(response.ends_with("finished"), "{response}");
  timeout(Duration::from_secs(2), server)
    .await
    .unwrap()
    .unwrap()
    .unwrap();
}

#[tokio::test]
async fn stalled_requests_do_not_make_shutdown_unbounded() {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let entered = std::sync::Arc::new(tokio::sync::Notify::new());
  let router = Router::new().route(
    "/stalled",
    get({
      let entered = entered.clone();
      move || {
        let entered = entered.clone();
        async move {
          entered.notify_one();
          std::future::pending::<String>().await
        }
      }
    }),
  );
  let (stop_tx, stop_rx) = oneshot::channel();
  let server = tokio::spawn(serve(
    listener,
    router,
    async {
      stop_rx.await?;
      Ok(())
    },
    Duration::from_millis(50),
  ));
  let client = tokio::spawn(response(
    TcpStream::connect(address).await.unwrap(),
    "/stalled",
  ));
  timeout(Duration::from_secs(2), entered.notified())
    .await
    .unwrap();
  stop_tx.send(()).unwrap();
  let error = timeout(Duration::from_secs(2), server)
    .await
    .unwrap()
    .unwrap()
    .unwrap_err();
  assert!(error.to_string().contains("shutdown timed out"));
  let client_result = timeout(Duration::from_secs(2), client)
    .await
    .unwrap()
    .unwrap();
  assert!(client_result.is_err() || client_result.unwrap().is_empty());
}

#[tokio::test]
async fn shutdown_signal_registration_failure_is_returned() {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let error = serve(
    listener,
    Router::new(),
    async { Err(anyhow!("signal setup failed")) },
    Duration::from_secs(1),
  )
  .await
  .unwrap_err();
  assert_eq!(error.to_string(), "signal setup failed");
}

#[cfg(unix)]
#[tokio::test]
async fn binary_handles_sigterm_and_closes_its_pool() {
  use std::process::Stdio;
  use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
  };

  let directory = tempfile::tempdir().unwrap();
  let reservation = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = reservation.local_addr().unwrap();
  drop(reservation);

  let pg = PgTempDB::async_new().await;
  let mut database = common::postgres_config_from_pg(&pg, "planneriti_test");
  database.name = common::fresh_database_name();
  database.pool.max_connections = 5;
  common::create_database(&pg, &database).await;
  let envs = vec![
    ("DB_HOST", database.host.clone()),
    ("DB_PORT", database.port.to_string()),
    ("DB_NAME", database.name.clone()),
    ("DB_USER", database.user.expose_secret().to_owned()),
    ("DB_PASSWORD", database.password.expose_secret().to_owned()),
    ("DB_SSL_MODE", "disable".to_owned()),
    ("API_KEY", "disposable-local-signal-test-key".to_owned()),
  ];

  let mut child = Command::new(env!("CARGO_BIN_EXE_planneriti-server-rust"))
    .current_dir(directory.path())
    .env_clear()
    .envs(std::env::vars_os().filter(|(name, _)| name == "LLVM_PROFILE_FILE"))
    .envs(envs)
    .env("ADMIN_SESSION_IDLE_TIMEOUT", "30m")
    .env("ADMIN_SESSION_MAX_LIFETIME", "8h")
    .env("ADMIN_SESSION_RETENTION", "30d")
    .env("ADMIN_SESSION_LAST_USED_UPDATE_INTERVAL", "5m")
    .env("ADMIN_SESSION_CLEANUP_RETRY_INTERVAL", "5m")
    .env("ADMIN_USERNAME", "admin")
    .env("ADMIN_PASSWORD_HASH", "$argon2id$v=19$m=19456,t=2,p=1$gLQ7X93jwuH9bL/SahbP1g$WOrobdWrRwM72wUN9VgkAq9/UVRMVoskBI8Q0av7T3I")
    .env("SERVER_PORT", address.port().to_string())
    .env("RATE_LIMIT_GENERAL_REPLENISH", "12s")
    .env("RATE_LIMIT_GENERAL_BURST", "60")
    .env("RATE_LIMIT_ADMIN_AUTH_REPLENISH", "12s")
    .env("RATE_LIMIT_ADMIN_AUTH_BURST", "60")
    .env("RATE_LIMIT_ADMIN_SESSION_IP_REPLENISH", "2s")
    .env("RATE_LIMIT_ADMIN_SESSION_IP_BURST", "30")
    .env("RATE_LIMIT_ADMIN_SESSION_ID_REPLENISH", "4s")
    .env("RATE_LIMIT_ADMIN_SESSION_ID_BURST", "15")
    .env("RATE_LIMIT_EXPENSIVE_REPLENISH", "12s")
    .env("RATE_LIMIT_EXPENSIVE_BURST", "5")
    .kill_on_drop(true)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
  let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
  timeout(Duration::from_secs(5), async {
    loop {
      let line = lines
        .next_line()
        .await
        .unwrap()
        .expect("Server exited before listening");
      if line.contains("HTTP server listening") {
        break;
      }
    }
  })
  .await
  .unwrap();
  assert!(
    response(TcpStream::connect(address).await.unwrap(), "/")
      .await
      .unwrap()
      .starts_with("HTTP/1.1 200")
  );
  let status = Command::new("kill")
    .args(["-TERM", &child.id().unwrap().to_string()])
    .status()
    .await
    .unwrap();
  assert!(status.success());
  assert!(
    timeout(Duration::from_secs(5), child.wait())
      .await
      .unwrap()
      .unwrap()
      .success()
  );
  let mut pool_closed = false;
  while let Some(line) = lines.next_line().await.unwrap() {
    pool_closed |= line.contains("Database connection pool closed");
  }
  assert!(pool_closed);
  assert!(TcpStream::connect(address).await.is_err());
  common::drop_database(&pg, &database).await;
}

#[tokio::test]
async fn shutdown_times_out_if_a_database_connection_is_still_checked_out() {
  use planneriti_server_rust::shutdown::close_database;

  let (state, _pg) = common::state().await;
  let connection = state.database.0.acquire().await.unwrap();
  tokio::time::pause();

  let error = close_database(&state.database).await.unwrap_err();
  assert_eq!(error.to_string(), "Database pool shutdown timed out");
  assert!(state.database.0.is_closed());

  tokio::time::resume();
  drop(connection);
  close_database(&state.database).await.unwrap();
}
