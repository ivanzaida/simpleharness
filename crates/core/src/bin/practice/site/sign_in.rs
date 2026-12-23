//! Where one signs in, to an account or to the MCP server that wants it. There is nothing to type: whoever opens the page
//! is signed in, and led back at once. With `&refuse` behind its address the sign-in is refused.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use serde_json::json;
use url::{Url, form_urlencoded};

use super::json as answered;
use super::servers;
use crate::scene::unique;

const RESOURCE: &str = "/.well-known/oauth-protected-resource";

struct Provider {
  /// Without the slash at its end.
  address: String,
  /// Codes and tokens that are good. They are gone with this program, as those are that the runner keeps.
  given: Mutex<HashSet<String>>,
}

impl Provider {
  fn given(&self) -> MutexGuard<'_, HashSet<String>> {
    self.given.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn give(&self) -> String {
    let given = unique();
    self.given().insert(given.clone());
    given
  }
}

/// `address` is that of the site.
pub fn routes(address: &Url) -> Router {
  let provider = Provider {
    address: address.as_str().trim_end_matches('/').into(),
    given: Mutex::default(),
  };
  Router::new()
    .route("/.well-known/oauth-authorization-server", get(about))
    .route(&format!("{RESOURCE}/{{*path}}"), get(about_resource))
    .route("/register", post(register))
    .route("/authorize", get(authorize))
    .route("/token", post(token))
    .route("/revoke", post(revoke))
    .route("/figma", any(figma))
    .with_state(Arc::new(provider))
}

/// What a client has to know (RFC 8414).
async fn about(State(provider): State<Arc<Provider>>) -> Response {
  let at = |path: &str| format!("{}/{path}", provider.address);
  let about = json!({
    "issuer": provider.address,
    "authorization_endpoint": at("authorize"),
    "token_endpoint": at("token"),
    "registration_endpoint": at("register"),
    "revocation_endpoint": at("revoke"),
    "response_types_supported": ["code"],
    "code_challenge_methods_supported": ["S256"],
  });
  answered(StatusCode::OK, &about)
}

/// Who gives out the tokens for something of ours (RFC 9728).
async fn about_resource(State(provider): State<Arc<Provider>>, uri: Uri) -> Response {
  let path = uri.path().trim_start_matches(RESOURCE);
  let about = json!({
    "resource": format!("{}{path}", provider.address), "authorization_servers": [provider.address],
  });
  answered(StatusCode::OK, &about)
}

async fn register(body: Bytes) -> Response {
  let wanted: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
  let client = json!({"client_id": "practice", "redirect_uris": wanted["redirect_uris"]});
  answered(StatusCode::CREATED, &client)
}

/// The page that the browser is led to.
async fn authorize(State(provider): State<Arc<Provider>>, uri: Uri) -> Response {
  let asked = fields(uri.query().unwrap_or_default().as_bytes());
  let back = asked.get("redirect_uri").and_then(|back| Url::parse(back).ok());
  let Some(mut back) = back else {
    return (StatusCode::BAD_REQUEST, "Nobody waits for this sign-in.").into_response();
  };
  let answer = match asked.contains_key("refuse") {
    true => ("error", "access_denied".to_owned()),
    false => ("code", provider.give()),
  };
  let state = asked.get("state").cloned().unwrap_or_default();
  back.query_pairs_mut().extend_pairs([answer, ("state", state)]);
  Redirect::to(back.as_str()).into_response()
}

async fn token(State(provider): State<Arc<Provider>>, body: Bytes) -> Response {
  let asked = fields(&body);
  let proof = asked.get("code").or(asked.get("refresh_token"));
  if !proof.is_some_and(|proof| provider.given().remove(proof)) {
    return answered(StatusCode::BAD_REQUEST, &json!({"error": "invalid_grant"}));
  }
  let tokens = json!({
    "access_token": provider.give(), "refresh_token": provider.give(), "token_type": "Bearer", "expires_in": 3600,
  });
  answered(StatusCode::OK, &tokens)
}

async fn revoke(State(provider): State<Arc<Provider>>, body: Bytes) {
  if let Some(token) = fields(&body).get("token") {
    provider.given().remove(token);
  }
}

/// The MCP server that wants a sign-in.
async fn figma(State(provider): State<Arc<Provider>>, method: Method, headers: HeaderMap, body: Bytes) -> Response {
  let token = headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());
  let token = token.and_then(|value| value.strip_prefix("Bearer "));
  if token.is_some_and(|token| provider.given().contains(token)) {
    return servers::figma(&method, &body);
  }
  let challenge = format!("Bearer resource_metadata=\"{}{RESOURCE}/figma\"", provider.address);
  (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, challenge)]).into_response()
}

fn fields(form: &[u8]) -> HashMap<String, String> {
  form_urlencoded::parse(form).into_owned().collect()
}
