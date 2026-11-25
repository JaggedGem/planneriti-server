use planneriti_server_rust::logging;

#[test]
fn logging_initializes_once_and_reports_repeated_initialization() {
  logging::init().unwrap();
  let error = logging::init().unwrap_err();
  assert!(
    error
      .to_string()
      .contains("Failed to initialize tracing subscriber"),
    "{error}"
  );
}
