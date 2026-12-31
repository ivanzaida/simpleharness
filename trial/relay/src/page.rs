use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS};
use axum::http::{HeaderName, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

const RULES: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self'; \
connect-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

const HTML: &str = "text/html; charset=utf-8";

pub async fn page(address: Uri) -> Response {
  let (kind, body): (&str, &'static [u8]) = match address.path() {
    "/" => (HTML, include_bytes!("../../web/index.html")),
    _ => return StatusCode::NOT_FOUND.into_response(),
  };
  let headers: [(HeaderName, &str); 5] = [
    (CONTENT_TYPE, kind),
    (CONTENT_SECURITY_POLICY, RULES),
    (X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (REFERRER_POLICY, "no-referrer"),
    (CACHE_CONTROL, "no-cache"),
  ];
  (headers, body).into_response()
}
