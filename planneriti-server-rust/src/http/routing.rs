use axum::{
  extract::Request,
  handler::Handler,
  http::{StatusCode, header},
  response::IntoResponse,
  routing::MethodRouter,
};

// todo: change the custom implementation to official axum implementation when the new version comes out
pub fn query<H, T, S>(handler: H) -> MethodRouter<S>
where
  H: Handler<T, S>,
  T: 'static,
  S: Clone + Send + Sync + 'static,
{
  MethodRouter::new().fallback(move |state: axum::extract::State<S>, request: Request| {
    let handler = handler.clone();

    async move {
      if request.method().as_str() == "QUERY" {
        handler.call(request, state.0).await
      } else {
        (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "QUERY")]).into_response()
      }
    }
  })
}
