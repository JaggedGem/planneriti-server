use std::{
  future::{Future, IntoFuture},
  net::SocketAddr,
  time::Duration,
};

use anyhow::{Context, Result};
use axum::Router;
use tokio::{net::TcpListener, sync::oneshot, time::timeout};

pub const HTTP_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(30);

// An injectable shutdown future allows the real TCP listener and request drain
// to be tested without changing process-wide signal handlers.
pub async fn serve(
  listener: TcpListener,
  router: Router,
  shutdown: impl Future<Output = Result<()>>,
  drain_timeout: Duration,
) -> Result<()> {
  let (stop_tx, stop_rx) = oneshot::channel();
  let server = axum::serve(
    listener,
    router.into_make_service_with_connect_info::<SocketAddr>(),
  )
  .with_graceful_shutdown(async {
    let _ = stop_rx.await;
  })
  .into_future();
  tokio::pin!(server, shutdown);

  tokio::select! {
    result = &mut server => result.context("HTTP server failed"),
    signal_result = &mut shutdown => {
      let _ = stop_tx.send(());
      tracing::info!("Waiting for active HTTP requests to finish");
      timeout(drain_timeout, &mut server).await
        .context("HTTP shutdown timed out; remaining tasks will terminate when the runtime exits")?
        .context("HTTP server failed")?;
      signal_result
    }
  }
}
