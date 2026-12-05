use axum::{
  extract::{Request, State},
  handler::Handler,
  http::{HeaderValue, Method, header},
  response::IntoResponse,
  routing::MethodRouter,
};

use crate::error::AppError;

pub fn query_method() -> Method {
  Method::from_bytes(b"QUERY").expect("QUERY is a valid HTTP method")
}

// Axum routes extension methods through MethodRouter's fallback.
pub fn query<H, T, S>(handler: H, additional_methods: &[Method]) -> MethodRouter<S>
where
  H: Handler<T, S>,
  T: 'static,
  S: Clone + Send + Sync + 'static,
{
  let mut methods = additional_methods.to_vec();

  if methods.contains(&Method::GET) && !methods.contains(&Method::HEAD) {
    methods.push(Method::HEAD);
  }

  let allow = methods
    .iter()
    .map(Method::as_str)
    .chain(std::iter::once("QUERY"))
    .collect::<Vec<_>>()
    .join(", ");

  let allow = HeaderValue::from_str(&allow).expect("Invalid Allow header");

  MethodRouter::new().fallback(move |State(state): State<S>, request: Request| {
    let handler = handler.clone();
    let allow = allow.clone();

    async move {
      if request.method().as_str() == "QUERY" {
        handler.call(request, state).await
      } else {
        ([(header::ALLOW, allow)], AppError::MethodNotAllowed).into_response()
      }
    }
  })
}
