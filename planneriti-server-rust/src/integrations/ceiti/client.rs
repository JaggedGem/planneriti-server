use crate::integrations::ceiti::{
  dto::{ApiResponse, ScheduleResponse},
  error::{CeitiError, CeitiResult},
};
use std::time::Duration;

const SCHEDULE_URL: &str = "https://api.orar.ceiti.md/trpc/schedule.active";
const MAX_SCHEDULE_BODY_BYTES: usize = 256 * 1024;

use reqwest::Client;

pub struct CeitiClient {
  http: Client,
  schedule_url: String,
}

impl CeitiClient {
  pub fn new() -> Result<Self, reqwest::Error> {
    let http = Client::builder()
      .timeout(Duration::from_secs(10))
      .connect_timeout(Duration::from_secs(3))
      .redirect(reqwest::redirect::Policy::none())
      .no_proxy()
      .build()?;

    Ok(Self {
      http,
      schedule_url: SCHEDULE_URL.to_owned(),
    })
  }

  #[cfg(test)]
  pub(crate) fn with_base_url(base_url: impl Into<String>) -> Self {
    Self {
      schedule_url: format!("{}/schedule.active", base_url.into()),
      ..Self::new().unwrap()
    }
  }

  pub async fn get_default_schedule(&self) -> CeitiResult<ScheduleResponse> {
    let mut response = self
      .http
      .get(&self.schedule_url)
      .send()
      .await
      .and_then(reqwest::Response::error_for_status)
      .map_err(|error| CeitiError::RequestFailed { error: Some(error) })?;
    if !response.status().is_success() {
      return Err(CeitiError::UnexpectedStatus(response.status()));
    }
    if response
      .content_length()
      .is_some_and(|size| size > MAX_SCHEDULE_BODY_BYTES as u64)
    {
      return Err(CeitiError::BodyTooLarge);
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
      .chunk()
      .await
      .map_err(|error| CeitiError::RequestFailed { error: Some(error) })?
    {
      if chunk.len() > MAX_SCHEDULE_BODY_BYTES - body.len() {
        return Err(CeitiError::BodyTooLarge);
      }
      body.extend_from_slice(&chunk);
    }
    let response: ApiResponse<ScheduleResponse> = serde_json::from_slice(&body)
      .map_err(|error| CeitiError::InvalidJson { error: Some(error) })?;

    Ok(response.result.data.json)
  }
}

#[cfg(test)]
mod tests {
  use pretty_assertions::assert_eq;
  use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
  };

  use super::*;

  async fn serve_once(
    status: &'static str,
    body: &'static str,
  ) -> (String, tokio::task::JoinHandle<()>) {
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

  #[tokio::test]
  async fn parses_successful_trpc_responses() {
    let (base_url, server) = serve_once(
      "200 OK",
      r#"{"result":{"data":{"json":{"importId":"abc","publishedAt":"2026-03-18T10:00:00Z","periods":[{"number":1,"startTime":"08:00","endTime":"09:20"}]}}}}"#,
    )
    .await;

    let response = CeitiClient::with_base_url(base_url)
      .get_default_schedule()
      .await
      .unwrap();
    server.await.unwrap();

    assert_eq!(response.import_id, "abc");
    assert_eq!(response.periods.len(), 1);
    assert_eq!(response.periods[0].number, 1);
    assert_eq!(response.periods[0].start_time, "08:00");
  }

  #[tokio::test]
  async fn reports_http_status_and_json_failures_separately() {
    let (base_url, server) = serve_once("500 Internal Server Error", "{}").await;
    assert!(matches!(
      CeitiClient::with_base_url(base_url)
        .get_default_schedule()
        .await,
      Err(CeitiError::RequestFailed { .. })
    ));
    server.await.unwrap();

    let (base_url, server) = serve_once("200 OK", "not-json").await;
    assert!(matches!(
      CeitiClient::with_base_url(base_url)
        .get_default_schedule()
        .await,
      Err(CeitiError::InvalidJson { .. })
    ));
    server.await.unwrap();
  }

  #[tokio::test]
  async fn bounds_chunked_upstream_responses() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
      let (mut socket, _) = listener.accept().await.unwrap();
      let mut request = [0_u8; 4096];
      let _ = socket.read(&mut request).await.unwrap();
      socket
        .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
        .await
        .unwrap();
      let size = MAX_SCHEDULE_BODY_BYTES + 1;
      socket
        .write_all(format!("{size:x}\r\n").as_bytes())
        .await
        .unwrap();
      let _ = socket.write_all(&vec![b' '; size]).await;
    });

    assert!(matches!(
      CeitiClient::with_base_url(format!("http://{address}"))
        .get_default_schedule()
        .await,
      Err(CeitiError::BodyTooLarge)
    ));
    server.await.unwrap();
  }

  #[tokio::test]
  async fn reports_connection_failures() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);

    assert!(matches!(
      CeitiClient::with_base_url(format!("http://{address}"))
        .get_default_schedule()
        .await,
      Err(CeitiError::RequestFailed { .. })
    ));
  }
}
