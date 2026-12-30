use std::collections::HashMap;
use std::error::Error;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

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
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::sync::Notify;
use url::Url;

use super::connection::{Trouble, sentence, short, understood};
use super::message;
use super::values::Hidden;
use super::words::Heard;
use crate::here::past_proxy;
use crate::mcp::{SignIn, SignInError};
use crate::reach;
use crate::secret::Secret;

pub trait Tokens: Send + Sync + 'static {
  fn token(&self) -> BoxFuture<'_, Result<Secret, SignInError>>;
  /// After this [`Self::token`] may not give the same one again.
  fn refused<'a>(&'a self, token: &'a Secret) -> BoxFuture<'a, Result<(), SignInError>>;
}

impl Tokens for SignIn {
  fn token(&self) -> BoxFuture<'_, Result<Secret, SignInError>> {
    Box::pin(SignIn::token(self))
  }

  fn refused<'a>(&'a self, token: &'a Secret) -> BoxFuture<'a, Result<(), SignInError>> {
    Box::pin(SignIn::refused(self, token))
  }
}

#[derive(Debug, thiserror::Error)]
pub enum Fault {
  #[error("{0}")]
  Lost(Told),
  /// What the server has done until then nobody knows.
  #[error("{0}")]
  Broke(Told),
  #[error("{0}")]
  Busy(Told),
  /// The server may have got the request.
  #[error("{0}")]
  Unanswered(Told),
  #[error("{0}")]
  Refused(Told),
  #[error("{0}")]
  Unreadable(Told),
}

pub type Refusal = StreamableHttpError<Fault>;
/// The last refusal, for where rmcp only says that it has hung up.
pub type Last = Arc<Mutex<Option<Trouble>>>;

#[derive(Clone)]
pub struct Web {
  name: Arc<str>,
  client: reqwest::Client,
  tokens: Option<Arc<dyn Tokens>>,
  headers: Arc<[String]>,
  hidden: Hidden,
  changed: Arc<Notify>,
  heard: Heard,
  greeted: Arc<AtomicBool>,
  last: Last,
}

/// It blocks for a moment, and connects to nothing yet.
pub fn transport(
  name: &str,
  server: &Url,
  headers: Vec<(String, Secret)>,
  tokens: Option<Arc<dyn Tokens>>,
  hidden: Hidden,
  changed: Arc<Notify>,
  heard: Heard,
) -> Result<(StreamableHttpClientTransport<Web>, Last), Told> {
  let named = headers.iter().map(|(name, _)| name.clone()).collect();
  let headers = headers
    .into_iter()
    .map(|(name, value)| header(&name, &value))
    .collect::<Result<HashMap<_, _>, _>>()?;
  let client = client(server).map_err(|error| told!("server.not_prepared_because", why = reach::why(name, &error)))?;
  let last = Last::default();
  let web = Web {
    name: name.into(),
    client,
    tokens: tokens.filter(|_| !headers.contains_key(&AUTHORIZATION)),
    headers: named,
    hidden,
    changed,
    heard,
    greeted: Arc::default(),
    last: last.clone(),
  };

  let mut config = StreamableHttpClientTransportConfig::with_uri(server.as_str())
    .custom_headers(headers)
    .max_concurrent_requests(64);
  let mut pauses = ExponentialBackoff::default();
  pauses.max_delay = Some(Duration::from_secs(60));
  config.retry_config = Arc::new(pauses);
  Ok((StreamableHttpClientTransport::with_client(web, config), last))
}

fn header(name: &str, value: &Secret) -> Result<(HeaderName, HeaderValue), Told> {
  let named =
    HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| told!("server.no_header_name", header = name))?;
  // A key is often pasted together with the end of its line.
  let mut value =
    HeaderValue::from_str(value.reveal().trim()).map_err(|_| told!("server.no_header_value", header = name))?;
  value.set_sensitive(true);
  Ok((named, value))
}

fn client(server: &Url) -> reqwest::Result<reqwest::Client> {
  let client = reqwest::Client::builder()
    .connect_timeout(Duration::from_secs(20))
    // As rmcp's own client does it: a stream that was not read to its end would hold up the next request.
    .pool_max_idle_per_host(0)
    .redirect(redirect::Policy::custom(follow));
  past_proxy(client, server).build()
}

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
  /// A token can be refused because it was taken back. A server that refuses a new one as well wants something else.
  async fn ask<T, A>(&self, ask: impl Fn(Option<String>) -> A) -> Result<T, Refusal>
  where
    A: Future<Output = Result<T, StreamableHttpError<reqwest::Error>>>,
  {
    let token = self.token().await?;
    let error = match ask(text(&token)).await {
      Ok(answer) => return Ok(answer),
      Err(error) => error,
    };
    if status(&error) == Some(401)
      && let (Some(tokens), Some(refused)) = (&self.tokens, &token)
    {
      tokens.refused(refused).await.or_else(|error| self.no_token(error))?;
      let newer = self.token().await?;
      if newer.is_some() && text(&newer) != text(&token) {
        return ask(text(&newer)).await.map_err(|error| self.refusal(error));
      }
    }
    Err(self.refusal(error))
  }

  async fn token(&self) -> Result<Option<Secret>, Refusal> {
    let Some(tokens) = &self.tokens else {
      return Ok(None);
    };
    match tokens.token().await {
      Ok(token) => {
        self.hidden.add_credential(&token);
        Ok(Some(token))
      }
      Err(error) => self.no_token(error).map(|()| None),
    }
  }

  /// That a sign-in is needed is no error yet: most servers want none, and one that does says so itself.
  fn no_token(&self, error: SignInError) -> Result<(), Refusal> {
    match error {
      SignInError::Needed => Ok(()),
      SignInError::Failed(why) => Err(Refusal::Client(Fault::Busy(self.harmless(why)))),
    }
  }

  fn harmless(&self, told: Told) -> Told {
    told.each(&|text| short(&self.hidden.in_failures().text(text.to_owned())))
  }

  fn refusal(&self, error: StreamableHttpError<reqwest::Error>) -> Refusal {
    let refusal = self.told(error);
    if let Some(trouble) = understood(&refusal) {
      *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(trouble);
    }
    refusal
  }

  /// rmcp logs this, so keys are hidden in here, and before it is cut: the beginning of one would not be known again.
  fn told(&self, error: StreamableHttpError<reqwest::Error>) -> Refusal {
    let own_sign_in = self.tokens.is_none();
    let status = status(&error);
    let broke = |error: &(dyn Error + 'static)| {
      let why = self.harmless(reach::why(&self.name, error));
      Fault::Broke(match &*why.key {
        "connection.broke_off" => told!("server.connection_broke"),
        _ => told!("server.connection_broke_because", why),
      })
    };
    // The sign-in finds an address and scopes in there, so it gets all of it or nothing.
    let challenge = |challenge: String| match self.hidden.has_key(&challenge) {
      true => String::new(),
      false => challenge,
    };
    Refusal::Client(match error {
      // rmcp deals with these.
      StreamableHttpError::SessionExpired => return Refusal::SessionExpired,
      StreamableHttpError::ServerDoesNotSupportSse => return Refusal::ServerDoesNotSupportSse,
      StreamableHttpError::AuthRequired(error) if !own_sign_in => {
        return Refusal::AuthRequired(AuthRequiredError::new(challenge(error.www_authenticate_header)));
      }
      StreamableHttpError::InsufficientScope(error) if !own_sign_in => {
        let challenge = challenge(error.www_authenticate_header);
        return Refusal::InsufficientScope(InsufficientScopeError::new(challenge, None));
      }
      // If the person has set headers, it may as well be a key in them that is wrong.
      _ if status == Some(401) && self.headers.is_empty() => {
        return Refusal::AuthRequired(AuthRequiredError::new(String::new()));
      }
      StreamableHttpError::HttpStatus(error) => unanswered(error.status),
      StreamableHttpError::UnexpectedContentType(kind) => {
        let kind = kind.map(|kind| Told::said(short(&self.hidden.in_failures().text(kind))));
        let kind = kind.unwrap_or_else(|| told!("server.no_content"));
        Fault::Unreadable(told!("server.other_content", kind))
      }
      StreamableHttpError::ReservedHeaderConflict(header) => Fault::Refused(told!("server.reserved_header", header)),
      StreamableHttpError::ResponseBodyTooLarge { max_size } => {
        Fault::Unreadable(told!("server.too_long", most = max_size >> 20))
      }
      StreamableHttpError::UnexpectedServerResponse(said) => match status {
        Some(status) => self.refused(status, &said),
        // What rmcp says about it has a piece of the answer in it that is cut anywhere, so it is left out.
        None => Fault::Unreadable(told!("server.not_mcp")),
      },
      StreamableHttpError::Client(error) => match status {
        Some(429) => unanswered(429),
        Some(status @ 400..=499) => self.refused(status, ""),
        Some(status) => unanswered(status),
        None if error.is_builder() => {
          let scheme = error.url().map_or("", Url::scheme);
          Fault::Refused(told!("server.other_scheme", scheme))
        }
        // reqwest 0.13 also calls it a timeout when a connection that was made falls silent.
        None if !error.is_connect() => broke(&error),
        None if error.is_timeout() => Fault::Lost(told!("server.silent")),
        None => {
          let why = self.harmless(reach::why(&self.name, &error));
          Fault::Lost(told!("server.not_reached", why))
        }
      },
      error => match status {
        Some(status) => self.refused(status, ""),
        None => broke(&error),
      },
    })
  }

  fn refused(&self, status: u16, said: &str) -> Fault {
    // rmcp keeps only the beginning of a long one.
    let is_cut = said.len() >= StreamableHttpResponseLimits::default().max_error_response_size;
    let said = said.split_once(": ").map_or("", |(_, body)| body.trim());
    let code = status.to_string();
    let what = match status {
      401 | 403 => match &*self.headers {
        [] => told!("server.refused_without_key", code),
        [header] => told!("server.refused_with_header", code, header),
        several => told!("server.refused_with_headers", code, headers = several.join("`, `")),
      },
      404 => told!("server.nothing_there", code),
      300..=399 => return Fault::Refused(told!("server.elsewhere", code)),
      _ => told!("server.request_refused", code),
    };
    if said.is_empty() || said.starts_with('<') {
      return Fault::Refused(what);
    }
    let said = match is_cut {
      true => self.hidden.in_failures().cut_text(said),
      false => self.hidden.in_failures().text(said.to_owned()),
    };
    let said = sentence(&short(&said));
    Fault::Refused(told!("server.and_says", what, said))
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

  fn overheard(&self, stream: BoxedSseResponse) -> BoxedSseResponse {
    let heard = self.heard.clone();
    stream
      .inspect(move |event| {
        let data = event.as_ref().ok().and_then(|event| event.data.as_deref());
        if let Some(Ok(message)) = data.map(serde_json::from_str) {
          heard.hear(&message);
        }
      })
      .boxed()
  }
}

/// Only 429 says that the server has not begun. Else one in front of it may have waited in vain for an answer.
fn unanswered(status: u16) -> Fault {
  let why = told!("server.cannot_answer", code = status.to_string());
  match status {
    429 => Fault::Busy(why),
    _ => Fault::Unanswered(why),
  }
}

fn text(token: &Option<Secret>) -> Option<String> {
  token.as_ref().map(|token| token.reveal().to_owned())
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
    message: ClientJsonRpcMessage,
    session: Option<Arc<str>>,
    _: Option<String>,
    headers: HashMap<HeaderName, HeaderValue>,
    limits: StreamableHttpResponseLimits,
  ) -> Result<StreamableHttpPostResponse, Refusal> {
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
      // rmcp has read this one itself. Half an emoji in it was an error above, and what the server said is lost.
      StreamableHttpPostResponse::Json(answer, session) => {
        let read = serde_json::to_value(&answer)
          .ok()
          .and_then(|answer| message::read(answer, &self.hidden));
        let unreadable = || Fault::Unreadable(told!("server.not_mcp"));
        let read = read.ok_or_else(|| Refusal::Client(unreadable()))?;
        // rmcp keeps nothing of what a server says when it is greeted anew.
        if greets {
          self.heard.hear(&read);
        }
        StreamableHttpPostResponse::Json(read, session)
      }
      StreamableHttpPostResponse::Sse(stream, session) => {
        let stream = self.stream(stream);
        let stream = if greets { self.overheard(stream) } else { stream };
        StreamableHttpPostResponse::Sse(stream, session)
      }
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
    let token = text(&self.token().await?);
    let said = self.client.delete_session(uri, session, token, headers).await;
    said.map_err(|error| self.refusal(error))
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
  use simpleharness_link::told;
  use simpleharness_link::told::Told;
  use tokio_util::task::AbortOnDropHandle;

  use super::{Fault, Last, Refusal, Tokens, Web, client};
  use crate::mcp::SignInError;
  use crate::mcp::servers::values::Hidden;
  use crate::mcp::servers::words::Heard;
  use crate::secret::Secret;

  type Asked = Arc<Mutex<Vec<Option<String>>>>;

  struct Given {
    tokens: Mutex<VecDeque<Result<&'static str, SignInError>>>,
    refused: Refused,
  }

  type Refused = Arc<Mutex<Vec<String>>>;

  impl Tokens for Given {
    fn token(&self) -> BoxFuture<'_, Result<Secret, SignInError>> {
      let next = self.tokens.lock().unwrap().pop_front().expect("one more question");
      Box::pin(ready(next.map(Secret::new)))
    }

    fn refused<'a>(&'a self, token: &'a Secret) -> BoxFuture<'a, Result<(), SignInError>> {
      self.refused.lock().unwrap().push(token.reveal().into());
      Box::pin(ready(Ok(())))
    }
  }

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
    refused: &Refused,
  ) -> Result<(), Refusal> {
    let tokens = Given {
      tokens: Mutex::new(tokens.into_iter().collect()),
      refused: refused.clone(),
    };
    let web = Web {
      name: "web".into(),
      client: client(&url.parse().unwrap()).unwrap(),
      tokens: Some(Arc::new(tokens)),
      headers: Arc::new([]),
      hidden: Hidden::default(),
      changed: Arc::default(),
      heard: Heard::default(),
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
    let told = Refused::default();
    let given_back = || std::mem::take(&mut *told.lock().unwrap());
    let bearer = |token: &str| Some(format!("Bearer {token}"));
    let needs_sign_in = |said: Result<(), Refusal>| {
      assert_eq!(said.unwrap_err().auth_challenge(), Some("Bearer scope=\"a\""));
    };
    let url = format!("{url}/mcp");
    let ask = async |tokens: &[_]| ask(url.clone(), tokens.to_vec(), &told).await;
    ask(&[Ok("old-token"), Ok("good-token")]).await.unwrap();
    assert_eq!(asked(), [bearer("old-token"), bearer("good-token")]);
    assert_eq!(given_back(), ["old-token"]);

    needs_sign_in(ask(&[Ok("old-token"), Ok("new-token")]).await);
    assert_eq!(asked(), [bearer("old-token"), bearer("new-token")]);
    assert_eq!(given_back(), ["old-token"]);
    needs_sign_in(ask(&[Ok("old-token"), Ok("old-token")]).await);
    assert_eq!(asked(), [bearer("old-token")]);
    needs_sign_in(ask(&[Ok("old-token"), Err(SignInError::Needed)]).await);
    assert_eq!(asked(), [bearer("old-token")]);
    given_back();

    needs_sign_in(ask(&[Err(SignInError::Needed)]).await);
    assert_eq!(asked(), [None]);
    let broken = || SignInError::Failed(Told::said("The sign-in is out of order."));
    let failed = |said| match said {
      Err(Refusal::Client(Fault::Busy(why))) => why.sentence == "The sign-in is out of order.",
      _ => false,
    };
    assert!(failed(ask(&[Err(broken())]).await));
    assert!(asked().is_empty() && given_back().is_empty());
    assert!(failed(ask(&[Ok("old-token"), Err(broken())]).await));
    let not_renewed = told!("sign_in.token_refused", server = "127.0.0.1", why = "no old-token");
    let said = ask(&[Ok("old-token."), Err(SignInError::Failed(not_renewed))]).await;
    let said = format!("{said:?}");
    assert!(said.contains("[hidden]") && !said.contains("old-token"), "{said}");
  }

  #[tokio::test]
  async fn servers_that_have_moved_get_our_headers_only_in_the_same_place() {
    let (url, asked, _served) = serve().await;
    let refused = Refused::default();
    ask(format!("{url}/old"), [Ok("good-token")], &refused).await.unwrap();
    assert_eq!(asked.lock().unwrap().len(), 1);
    let away = ask(format!("{url}/away"), [Ok("good-token")], &refused).await;
    let Err(Refusal::Client(Fault::Refused(why))) = away else {
      panic!("{away:?}")
    };
    assert!(
      why
        .sentence
        .starts_with("The address leads to another place (HTTP 307)."),
      "{why}"
    );
  }
}
