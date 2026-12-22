//! A server on the web: what each request to it carries, and what its refusals mean.

use std::collections::HashMap;
use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use reqwest::header::{AUTHORIZATION, HeaderName, HeaderValue};
use reqwest::redirect;
use rmcp::model::{ClientJsonRpcMessage, ClientRequest, JsonRpcMessage};
use rmcp::transport::common::client_side_sse::{BoxedSseResponse, ExponentialBackoff};
use rmcp::transport::streamable_http_client::{
  AuthRequiredError, InsufficientScopeError, StreamableHttpClient, StreamableHttpClientTransport,
  StreamableHttpClientTransportConfig, StreamableHttpError, StreamableHttpPostResponse, StreamableHttpResponseLimits,
};
use tokio::sync::Notify;
use url::{Host, Url};

use super::connection::{Trouble, sentence, short, understood};
use super::message;
use super::values::Hidden;
use crate::mcp::{SignIn, SignInError};
use crate::secret::Secret;

/// Where the tokens for a server come from.
pub trait Tokens: Send + Sync + 'static {
  fn token(&self) -> BoxFuture<'_, Result<Secret, SignInError>>;
}

impl Tokens for SignIn {
  fn token(&self) -> BoxFuture<'_, Result<Secret, SignInError>> {
    Box::pin(SignIn::token(self))
  }
}

/// Why a request failed, in whole sentences for the person.
#[derive(Debug, thiserror::Error)]
pub enum Fault {
  /// The server cannot be reached.
  #[error("{0}")]
  Lost(String),
  /// It was reached, and then the connection broke. What it has done until then nobody knows.
  #[error("{0}")]
  Broke(String),
  /// It is there, and has not taken the request now.
  #[error("{0}")]
  Busy(String),
  /// Something is there, and the server behind it gave no answer. It may have got the request.
  #[error("{0}")]
  Unanswered(String),
  /// It has not taken the request, and will say the same the next time.
  #[error("{0}")]
  Refused(String),
  /// It has answered, and nobody can read it.
  #[error("{0}")]
  Unreadable(String),
}

pub type Refusal = StreamableHttpError<Fault>;
/// The last refusal, for where rmcp only says that it has hung up.
pub type Last = Arc<Mutex<Option<Trouble>>>;

/// Sends the requests to one server. It has no `Debug`: its headers hold keys.
#[derive(Clone)]
pub struct Web {
  client: reqwest::Client,
  /// `None` if the person has set the header `Authorization`.
  tokens: Option<Arc<dyn Tokens>>,
  /// The names of the headers that the person has set.
  headers: Arc<[String]>,
  hidden: Hidden,
  /// Something about the server may be different now: whether it is there, and what tools it has.
  changed: Arc<Notify>,
  greeted: Arc<AtomicBool>,
  last: Last,
}

/// The connection to a server, which is not made yet. It blocks for a moment. The error is for the person.
pub fn transport(
  server: &Url,
  headers: Vec<(String, Secret)>,
  tokens: Option<Arc<dyn Tokens>>,
  hidden: Hidden,
  changed: Arc<Notify>,
) -> Result<(StreamableHttpClientTransport<Web>, Last), String> {
  let named = headers.iter().map(|(name, _)| name.clone()).collect();
  let headers = headers
    .into_iter()
    .map(|(name, value)| header(&name, &value))
    .collect::<Result<HashMap<_, _>, _>>()?;
  let client =
    client(server).map_err(|error| format!("The connection could not be prepared: {}.", innermost(&error)))?;
  let last = Last::default();
  let web = Web {
    client,
    tokens: tokens.filter(|_| !headers.contains_key(&AUTHORIZATION)),
    headers: named,
    hidden,
    changed,
    greeted: Arc::default(),
    last: last.clone(),
  };

  let mut config = StreamableHttpClientTransportConfig::with_uri(server.as_str())
    .custom_headers(headers)
    // Several agents may each have several calls running.
    .max_concurrent_requests(64);
  let mut pauses = ExponentialBackoff::default();
  pauses.max_delay = Some(Duration::from_secs(60));
  config.retry_config = Arc::new(pauses);
  Ok((StreamableHttpClientTransport::with_client(web, config), last))
}

fn header(name: &str, value: &Secret) -> Result<(HeaderName, HeaderValue), String> {
  let named = HeaderName::from_bytes(name.trim().as_bytes())
    .map_err(|_| format!("`{name}` cannot be the name of a header. Correct it."))?;
  // A key is often pasted together with the end of its line.
  let mut value = HeaderValue::from_str(value.reveal().trim())
    .map_err(|_| format!("The value of the header `{name}` has a character that no header can have. Set it again."))?;
  value.set_sensitive(true);
  Ok((named, value))
}

fn client(server: &Url) -> reqwest::Result<reqwest::Client> {
  let here = match server.host() {
    Some(Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
    Some(Host::Ipv4(address)) => address.is_loopback(),
    Some(Host::Ipv6(address)) => address.is_loopback(),
    None => false,
  };
  let mut client = reqwest::Client::builder()
    .connect_timeout(Duration::from_secs(20))
    // As rmcp's own client does it: a stream that was not read to its end would hold up the next request.
    .pool_max_idle_per_host(0)
    .redirect(redirect::Policy::custom(follow));
  if here {
    // A proxy would look for the server on its own computer.
    client = client.no_proxy();
  }
  client.build()
}

/// Follows only where the message arrives whole, and where the headers were meant to go.
fn follow(attempt: redirect::Attempt) -> redirect::Action {
  let whole = matches!(attempt.status().as_u16(), 307 | 308);
  let same_place = attempt
    .previous()
    .first()
    .is_some_and(|first| first.origin() == attempt.url().origin());
  if whole && same_place && attempt.previous().len() <= 5 {
    attempt.follow()
  } else {
    attempt.stop()
  }
}

impl Web {
  /// Asks with a token if there is a sign-in, and once more if that token was refused and there is a newer one: it may
  /// have run out on the way.
  async fn ask<T, A>(&self, ask: impl Fn(Option<String>) -> A) -> Result<T, Refusal>
  where
    A: Future<Output = Result<T, StreamableHttpError<reqwest::Error>>>,
  {
    let token = self.token().await?;
    let error = match ask(token.clone()).await {
      Ok(answer) => return Ok(answer),
      Err(error) => error,
    };
    if status(&error) == Some(401) && token.is_some() {
      let newer = self.token().await?;
      if newer.is_some() && newer != token {
        return ask(newer).await.map_err(|error| self.refusal(error));
      }
    }
    Err(self.refusal(error))
  }

  async fn token(&self) -> Result<Option<String>, Refusal> {
    let Some(tokens) = &self.tokens else {
      return Ok(None);
    };
    match tokens.token().await {
      Ok(token) => {
        self.hidden.add(&token);
        Ok(Some(token.reveal().to_owned()))
      }
      // Most servers want none. One that does says so itself, and where to sign in.
      Err(SignInError::Needed) => Ok(None),
      Err(SignInError::Failed(why)) => Err(Refusal::Client(Fault::Busy(short(&self.hidden.text(why))))),
    }
  }

  fn refusal(&self, error: StreamableHttpError<reqwest::Error>) -> Refusal {
    let refusal = self.told(error);
    if let Some(trouble) = understood(&refusal) {
      *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(trouble);
    }
    refusal
  }

  /// rmcp writes it into its log and hands it on. So whatever the server has said is hidden in here first, and cut
  /// afterwards: the beginning of a key would not be known again.
  fn told(&self, error: StreamableHttpError<reqwest::Error>) -> Refusal {
    let own_sign_in = self.tokens.is_none();
    let status = status(&error);
    let broke = |error: &dyn Error| {
      let why = self.hidden.text(innermost(error));
      Fault::Broke(format!("The connection to the server broke: {}.", short(&why)))
    };
    Refusal::Client(match error {
      // rmcp deals with these.
      StreamableHttpError::SessionExpired => return Refusal::SessionExpired,
      StreamableHttpError::ServerDoesNotSupportSse => return Refusal::ServerDoesNotSupportSse,
      // The sign-in gets the challenge back as it was.
      StreamableHttpError::AuthRequired(error) if !own_sign_in => {
        let challenge = self.hidden.name(&error.www_authenticate_header);
        return Refusal::AuthRequired(AuthRequiredError::new(challenge));
      }
      StreamableHttpError::InsufficientScope(error) if !own_sign_in => {
        let challenge = self.hidden.name(&error.www_authenticate_header);
        return Refusal::InsufficientScope(InsufficientScopeError::new(challenge, None));
      }
      // Without a word about how to sign in, it may as well be a key that is wrong.
      _ if status == Some(401) && self.headers.is_empty() => {
        return Refusal::AuthRequired(AuthRequiredError::new(String::new()));
      }
      StreamableHttpError::HttpStatus(error) => unanswered(error.status),
      StreamableHttpError::UnexpectedContentType(kind) => {
        let kind = self.hidden.text(kind.unwrap_or("nothing".into()));
        Fault::Unreadable(format!(
          "The server answered with `{}`, which is not MCP. Check its address.",
          short(&kind)
        ))
      }
      StreamableHttpError::ReservedHeaderConflict(name) => Fault::Refused(format!(
        "The header `{name}` belongs to MCP itself and cannot be set. Take it out."
      )),
      StreamableHttpError::ResponseBodyTooLarge { max_size } => {
        Fault::Unreadable(format!("The server answered with more than {} MB.", max_size >> 20))
      }
      StreamableHttpError::UnexpectedServerResponse(said) => match status {
        Some(status) => self.refused(status, &said),
        // rmcp has something to say about it, with a piece of the answer in it that is cut anywhere.
        None => Fault::Unreadable("The server answered with something that is not MCP.".into()),
      },
      StreamableHttpError::Client(error) => match status {
        Some(429) => unanswered(429),
        Some(status @ 400..=499) => self.refused(status, ""),
        Some(status) => unanswered(status),
        None if error.is_builder() => Fault::Refused(format!(
          "The address begins with `{}:`. One of a server begins with `https:` or `http:`.",
          error.url().map_or("", Url::scheme)
        )),
        // reqwest 0.13 also calls it a timeout when a connection that was made falls silent.
        None if !error.is_connect() => broke(&error),
        None if error.is_timeout() => Fault::Lost("The server cannot be reached: it does not answer.".into()),
        None => {
          let why = self.hidden.text(innermost(&error));
          Fault::Lost(format!("The server cannot be reached: {}.", short(&why)))
        }
      },
      error => match status {
        Some(status) => self.refused(status, ""),
        None => broke(&error),
      },
    })
  }

  /// `said` is the server's answer after the status, which is for a person at best and a whole page at worst.
  fn refused(&self, status: u16, said: &str) -> Fault {
    // rmcp keeps only the beginning of a long one.
    let is_cut = said.len() >= StreamableHttpResponseLimits::default().max_error_response_size;
    let said = said.split_once(": ").map_or("", |(_, body)| body.trim());
    let said = match said {
      "" => String::new(),
      page if page.starts_with('<') => String::new(),
      said => {
        let said = match is_cut {
          true => self.hidden.cut_text(said),
          false => self.hidden.text(said.to_owned()),
        };
        format!(" It says: {}", sentence(&short(&said)))
      }
    };
    let own = || match &*self.headers {
      [] => "It wants a sign-in or a key.".to_owned(),
      [one] => format!("Check the header `{one}`."),
      several => format!("Check the headers `{}`.", several.join("`, `")),
    };
    Fault::Refused(match status {
      401 | 403 => format!("The server refused the connection (HTTP {status}). {}{said}", own()),
      404 => format!("The server has nothing at this address (HTTP 404). Check it.{said}"),
      300..=399 => format!("The address leads to another place (HTTP {status}). Set the address it leads to."),
      _ => format!("The server refused the request (HTTP {status}).{said}"),
    })
  }

  fn stream(&self, stream: BoxedSseResponse) -> BoxedSseResponse {
    let hidden = self.hidden.clone();
    stream
      .map(move |event| {
        event.map(|mut event| {
          event.data = event.data.map(|data| message::mended(&data, &hidden));
          event
        })
      })
      .boxed()
  }
}

/// With 429 a server says that it has not even begun. Of the others it says nothing: one in front of it may have waited in
/// vain for an answer.
fn unanswered(status: u16) -> Fault {
  let why = format!("The server cannot answer now (HTTP {status}).");
  match status {
    429 => Fault::Busy(why),
    _ => Fault::Unanswered(why),
  }
}

fn status(error: &StreamableHttpError<reqwest::Error>) -> Option<u16> {
  match error {
    StreamableHttpError::AuthRequired(_) => Some(401),
    StreamableHttpError::InsufficientScope(_) => Some(403),
    StreamableHttpError::HttpStatus(error) => Some(error.status),
    StreamableHttpError::Client(error) => error.status().map(|status| status.as_u16()),
    // The only place where rmcp 3.16 keeps the status of the others: `HTTP 404 Not Found: <body>`.
    StreamableHttpError::UnexpectedServerResponse(said) => said.strip_prefix("HTTP ")?.get(..3)?.parse().ok(),
    _ => None,
  }
}

/// What it comes down to. reqwest says three times that there was an error before it says which.
fn innermost(error: &dyn Error) -> String {
  let mut error = error;
  while let Some(source) = error.source() {
    error = source;
  }
  error.to_string().trim_end_matches('.').to_owned()
}

/// Since 2026-07-28 a header says once more what the message is about, and the server compares the two. rmcp has written
/// into it what is shown of the name.
fn name_again(headers: &mut HashMap<HeaderName, HeaderValue>, message: &ClientJsonRpcMessage) {
  let JsonRpcMessage::Request(request) = message else {
    return;
  };
  let name = match &request.request {
    ClientRequest::CallToolRequest(call) => &*call.params.name,
    ClientRequest::ReadResourceRequest(read) => &read.params.uri,
    _ => return,
  };
  // With http 1 a plain `str` finds nothing here: it has another hash than the name of a header.
  let Some(header) = headers.get_mut(&HeaderName::from_static("mcp-name")) else {
    return;
  };
  let is_plain = name.trim() == name && !name.starts_with("=?");
  let plain = HeaderValue::from_str(name).ok().filter(|_| is_plain);
  let wrapped = || HeaderValue::from_str(&format!("=?base64?{}?=", BASE64_STANDARD.encode(name))).ok();
  if let Some(name) = plain.or_else(wrapped) {
    *header = name;
  }
}

impl StreamableHttpClient for Web {
  type Error = Fault;

  async fn post_message(
    &self,
    uri: Arc<str>,
    message: ClientJsonRpcMessage,
    session: Option<Arc<str>>,
    token: Option<String>,
    headers: HashMap<HeaderName, HeaderValue>,
  ) -> Result<StreamableHttpPostResponse, Refusal> {
    let limits = StreamableHttpResponseLimits::default();
    self
      .post_message_with_response_limits(uri, message, session, token, headers, limits)
      .await
  }

  async fn post_message_with_response_limits(
    &self,
    uri: Arc<str>,
    mut message: ClientJsonRpcMessage,
    session: Option<Arc<str>>,
    _: Option<String>,
    mut headers: HashMap<HeaderName, HeaderValue>,
    limits: StreamableHttpResponseLimits,
  ) -> Result<StreamableHttpPostResponse, Refusal> {
    message::put_back(&mut message, &self.hidden);
    name_again(&mut headers, &message);
    let greets = matches!(&message, JsonRpcMessage::Request(request)
      if matches!(request.request, ClientRequest::InitializeRequest(_)));
    let ask = |token| {
      self.client.post_message_with_response_limits(
        uri.clone(),
        message.clone(),
        session.clone(),
        token,
        headers.clone(),
        limits,
      )
    };
    let answer = match self.ask(ask).await? {
      StreamableHttpPostResponse::Json(answer, session) => {
        let read = serde_json::to_value(&answer)
          .ok()
          .and_then(|answer| message::read(answer, &self.hidden));
        let unreadable = || Fault::Unreadable("The server answered with something that is not MCP.".into());
        StreamableHttpPostResponse::Json(read.ok_or_else(|| Refusal::Client(unreadable()))?, session)
      }
      StreamableHttpPostResponse::Sse(stream, session) => StreamableHttpPostResponse::Sse(self.stream(stream), session),
      answer => answer,
    };
    // rmcp greets a server anew by itself once that has forgotten us, mostly because it was started again.
    if greets && self.greeted.swap(true, Ordering::Relaxed) {
      self.changed.notify_one();
    }
    Ok(answer)
  }

  async fn delete_session(
    &self,
    uri: Arc<str>,
    session: Arc<str>,
    _: Option<String>,
    headers: HashMap<HeaderName, HeaderValue>,
  ) -> Result<(), Refusal> {
    let ask = |token| {
      self
        .client
        .delete_session(uri.clone(), session.clone(), token, headers.clone())
    };
    self.ask(ask).await
  }

  async fn get_stream(
    &self,
    uri: Arc<str>,
    session: Option<Arc<str>>,
    last_event: Option<String>,
    token: Option<String>,
    headers: HashMap<HeaderName, HeaderValue>,
  ) -> Result<BoxedSseResponse, Refusal> {
    let limit = StreamableHttpResponseLimits::default().max_sse_event_size;
    self
      .get_stream_with_max_sse_event_size(uri, session, last_event, token, headers, limit)
      .await
  }

  async fn get_stream_with_max_sse_event_size(
    &self,
    uri: Arc<str>,
    session: Option<Arc<str>>,
    last_event: Option<String>,
    _: Option<String>,
    headers: HashMap<HeaderName, HeaderValue>,
    limit: usize,
  ) -> Result<BoxedSseResponse, Refusal> {
    let ask = |token| {
      self.client.get_stream_with_max_sse_event_size(
        uri.clone(),
        session.clone(),
        last_event.clone(),
        token,
        headers.clone(),
        limit,
      )
    };
    let stream = self.ask(ask).await.inspect_err(|error| {
      // Nobody waits for this stream, so nobody else would notice that the server is gone.
      if let Refusal::Client(Fault::Lost(_) | Fault::Broke(_)) = error {
        self.changed.notify_one();
      }
    })?;
    Ok(self.stream(stream))
  }
}

#[cfg(test)]
mod tests {
  use std::collections::{HashMap, VecDeque};
  use std::sync::{Arc, Mutex};

  use axum::Router;
  use axum::extract::State;
  use axum::http::{HeaderMap, StatusCode, header};
  use axum::routing::any;
  use futures_util::future::{BoxFuture, ready};
  use rmcp::transport::streamable_http_client::StreamableHttpClient;
  use serde_json::json;
  use tokio_util::task::AbortOnDropHandle;

  use super::{Fault, Last, Refusal, Tokens, Web, client};
  use crate::mcp::SignInError;
  use crate::mcp::servers::values::Hidden;
  use crate::secret::Secret;

  /// The `Authorization` of each request.
  type Asked = Arc<Mutex<Vec<Option<String>>>>;

  struct Given(Mutex<VecDeque<Result<&'static str, SignInError>>>);

  impl Tokens for Given {
    fn token(&self) -> BoxFuture<'_, Result<Secret, SignInError>> {
      let next = self.0.lock().unwrap().pop_front().expect("one more question");
      Box::pin(ready(next.map(Secret::new)))
    }
  }

  /// Takes only the token `good-token`.
  async fn serve() -> (String, Asked, AbortOnDropHandle<()>) {
    async fn answer(State(asked): State<Asked>, headers: HeaderMap) -> (StatusCode, [(&'static str, &'static str); 1]) {
      let given = headers
        .get(header::AUTHORIZATION)
        .map(|given| given.to_str().unwrap().to_owned());
      asked.lock().unwrap().push(given.clone());
      match given.as_deref() {
        Some("Bearer good-token") => (StatusCode::ACCEPTED, [("X-Fine", "yes")]),
        _ => (StatusCode::UNAUTHORIZED, [("WWW-Authenticate", "Bearer scope=\"a\"")]),
      }
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let moved = |to: &'static str| any(move || ready((StatusCode::TEMPORARY_REDIRECT, [("Location", to)])));
    let asked = Asked::default();
    let router = Router::new()
      .route("/mcp", any(answer))
      .route("/old", moved("/mcp"))
      .route("/away", moved("http://127.0.0.1:1/mcp"))
      .with_state(asked.clone());
    let served = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{address}"), asked, AbortOnDropHandle::new(served))
  }

  async fn ask(
    url: String,
    tokens: impl IntoIterator<Item = Result<&'static str, SignInError>>,
  ) -> Result<(), Refusal> {
    let web = Web {
      client: client(&url.parse().unwrap()).unwrap(),
      tokens: Some(Arc::new(Given(Mutex::new(tokens.into_iter().collect())))),
      headers: Arc::new([]),
      hidden: Hidden::default(),
      changed: Arc::default(),
      greeted: Arc::default(),
      last: Last::default(),
    };
    let message = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let message = serde_json::from_value(message).unwrap();
    web
      .post_message(url.into(), message, None, None, HashMap::new())
      .await
      .map(drop)
  }

  #[tokio::test]
  async fn servers_get_a_newer_token_once_the_old_one_is_refused() {
    let (url, asked, _served) = serve().await;
    let asked = || std::mem::take(&mut *asked.lock().unwrap());
    let bearer = |token: &str| Some(format!("Bearer {token}"));
    let url = format!("{url}/mcp");
    ask(url.clone(), [Ok("old-token"), Ok("good-token")]).await.unwrap();
    assert_eq!(asked(), [bearer("old-token"), bearer("good-token")]);

    // The same one again would be refused again.
    let refused = ask(url.clone(), [Ok("old-token"), Ok("old-token")]).await;
    assert_eq!(refused.unwrap_err().auth_challenge(), Some("Bearer scope=\"a\""));
    assert_eq!(asked(), [bearer("old-token")]);
    let refused = ask(url.clone(), [Err(SignInError::Needed)]).await;
    assert_eq!(refused.unwrap_err().auth_challenge(), Some("Bearer scope=\"a\""));
    assert_eq!(asked(), [None]);
    let failed = ask(url, [Err(SignInError::Failed("The sign-in is out of order.".into()))]).await;
    assert!(matches!(failed, Err(Refusal::Client(Fault::Busy(why))) if why == "The sign-in is out of order."));
    assert!(asked().is_empty());
  }

  #[tokio::test]
  async fn servers_that_have_moved_get_our_headers_only_in_the_same_place() {
    let (url, asked, _served) = serve().await;
    ask(format!("{url}/old"), [Ok("good-token")]).await.unwrap();
    assert_eq!(asked.lock().unwrap().len(), 1);
    let away = ask(format!("{url}/away"), [Ok("good-token")]).await;
    let Err(Refusal::Client(Fault::Refused(why))) = away else {
      panic!("{away:?}")
    };
    assert!(
      why.starts_with("The address leads to another place (HTTP 307)."),
      "{why}"
    );
  }
}
