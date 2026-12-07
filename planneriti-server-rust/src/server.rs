use std::{future::Future, time::Duration};

use anyhow::{Context, Result};
use axum::{Router, extract::ConnectInfo};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::{
  net::TcpListener,
  sync::watch,
  task::JoinSet,
  time::{sleep, timeout},
};
use tower::ServiceExt;

pub const HTTP_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(30);
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: usize = 512;
const MAX_HTTP_BUFFER_BYTES: usize = 32 * 1024;

pub async fn serve(
  listener: TcpListener,
  router: Router,
  shutdown: impl Future<Output = Result<()>>,
  drain_timeout: Duration,
) -> Result<()> {
  let (stop, stopping) = watch::channel(());
  let mut connections = JoinSet::new();
  let mut http = http1::Builder::new();
  http
    .timer(TokioTimer::new())
    .header_read_timeout(HEADER_READ_TIMEOUT)
    .max_buf_size(MAX_HTTP_BUFFER_BYTES);
  tokio::pin!(shutdown);

  let signal_result = loop {
    tokio::select! {
      biased;
      result = &mut shutdown => break result,
      Some(result) = connections.join_next() => {
        if let Err(error) = result {
          tracing::error!(%error, "HTTP connection task failed");
        }
      }
      result = listener.accept(), if connections.len() < MAX_CONNECTIONS => {
        let (stream, peer) = match result {
          Ok(connection) => connection,
          Err(error) => {
            tracing::warn!(%error, "Could not accept an HTTP connection");
            sleep(Duration::from_millis(100)).await;
            continue;
          }
        };
        let router = router.clone();
        let mut stopping = stopping.clone();
        let service = service_fn(move |mut request: axum::http::Request<hyper::body::Incoming>| {
          request.extensions_mut().insert(ConnectInfo(peer));
          router.clone().oneshot(request)
        });
        let connection = http.serve_connection(TokioIo::new(stream), service);

        connections.spawn(async move {
          tokio::pin!(connection);
          let result = tokio::select! {
            result = &mut connection => result,
            _ = stopping.changed() => {
              connection.as_mut().graceful_shutdown();
              connection.await
            }
          };
          if let Err(error) = result {
            tracing::debug!(%error, "HTTP connection closed");
          }
        });
      }
    }
  };

  drop(listener);
  stop.send_replace(());
  tracing::info!("Waiting for active HTTP requests to finish");
  timeout(drain_timeout, async {
    while let Some(result) = connections.join_next().await {
      if let Err(error) = result {
        tracing::error!(%error, "HTTP connection task failed");
      }
    }
  })
  .await
  .context("HTTP shutdown timed out; remaining connections were cancelled")?;
  signal_result
}
