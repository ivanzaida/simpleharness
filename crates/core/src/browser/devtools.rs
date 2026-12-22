//! The browser's DevTools protocol: calls with a number, their answers, and events, all over one WebSocket.
//!
//! Described at chromedevtools.github.io/devtools-protocol. Checked against what Edge 159.0.4402.72 says of itself.

use std::collections::HashMap;

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{WebSocketStream, client_async_with_config};
use tokio_util::sync::{CancellationToken, DropGuard};
use tokio_util::task::AbortOnDropHandle;

/// The browser sends an answer in one piece, and writes a letter like `ж` as six. What we ask for is far smaller.
const LONGEST_MESSAGE: usize = 256 * 1024 * 1024;

#[derive(Clone, Debug, thiserror::Error)]
pub enum CallError {
  #[error("the browser refused `{method}`: {message}")]
  Refused { method: &'static str, message: String },
  #[error("the browser is gone")]
  Gone,
}

#[derive(Debug)]
pub struct Event {
  pub method: String,
  pub params: Value,
}

/// The connection to a browser. Dropping it ends the connection.
pub struct Devtools {
  orders: mpsc::UnboundedSender<Order>,
  gone: CancellationToken,
  _work: AbortOnDropHandle<()>,
}

enum Order {
  Call {
    /// Of the page that is meant, `None` for the browser itself.
    session: Option<String>,
    method: &'static str,
    params: Value,
    answer: oneshot::Sender<Result<Value, CallError>>,
  },
  Listen {
    session: String,
    to: mpsc::UnboundedSender<Event>,
  },
}

impl Devtools {
  /// `path` is what the browser wrote beside its port.
  pub async fn connect(port: u16, path: &str) -> Result<Self, String> {
    let to = TcpStream::connect(("127.0.0.1", port)).await;
    let to = to.map_err(|error| error.to_string())?;
    let config = WebSocketConfig::default()
      .max_message_size(Some(LONGEST_MESSAGE))
      .max_frame_size(Some(LONGEST_MESSAGE));
    let address = format!("ws://127.0.0.1:{port}{path}");
    let socket = client_async_with_config(address, to, Some(config)).await;
    let (socket, _) = socket.map_err(|error| error.to_string())?;
    Ok(Self::on(socket))
  }

  fn on(socket: WebSocketStream<impl AsyncRead + AsyncWrite + Unpin + Send + 'static>) -> Self {
    let (orders, taken) = mpsc::unbounded_channel();
    let gone = CancellationToken::new();
    let over = gone.clone().drop_guard();
    Self {
      orders,
      gone,
      _work: AbortOnDropHandle::new(tokio::spawn(serve(socket, taken, over))),
    }
  }

  /// Sends the call at once, also when nobody waits for its answer.
  pub fn call(
    &self,
    session: Option<&str>,
    method: &'static str,
    params: Value,
  ) -> impl Future<Output = Result<Value, CallError>> + Send + use<> {
    let (answer, answered) = oneshot::channel();
    let _ = self.orders.send(Order::Call {
      session: session.map(Into::into),
      method,
      params,
      answer,
    });
    async move { answered.await.unwrap_or(Err(CallError::Gone)) }
  }

  /// The events of a page from now on.
  pub fn listen(&self, session: &str) -> mpsc::UnboundedReceiver<Event> {
    let (to, events) = mpsc::unbounded_channel();
    let _ = self.orders.send(Order::Listen {
      session: session.into(),
      to,
    });
    events
  }

  /// Until the browser is gone.
  pub async fn gone(&self) {
    self.gone.cancelled().await;
  }
}

/// Whatever the browser says. A new version adds fields and events, so what is not known here is passed over.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
  id: Option<u64>,
  result: Option<Value>,
  error: Option<Fault>,
  method: Option<String>,
  #[serde(default)]
  params: Value,
  session_id: Option<String>,
}

#[derive(Deserialize)]
struct Fault {
  message: String,
}

async fn serve(
  mut socket: WebSocketStream<impl AsyncRead + AsyncWrite + Unpin>,
  mut orders: mpsc::UnboundedReceiver<Order>,
  _over: DropGuard,
) {
  let mut waiting = HashMap::new();
  let mut listening = HashMap::<String, mpsc::UnboundedSender<Event>>::new();
  let mut last = 0u64;
  loop {
    tokio::select! {
      order = orders.recv() => match order {
        None => return,
        Some(Order::Listen { session, to }) => {
          listening.retain(|_, to| !to.is_closed());
          listening.insert(session, to);
        }
        Some(Order::Call { session, method, params, answer }) => {
          last += 1;
          let mut call = json!({"id": last, "method": method, "params": params});
          if let Some(session) = session {
            call["sessionId"] = session.into();
          }
          waiting.insert(last, (method, answer));
          if let Err(error) = socket.send(Message::text(call.to_string())).await {
            tracing::debug!(%error, "the browser takes no more calls");
            return;
          }
        }
      },
      message = socket.next() => {
        let text = match message {
          Some(Ok(Message::Text(text))) => text,
          Some(Ok(Message::Close(_)) | Err(_)) | None => return,
          Some(Ok(_)) => continue,
        };
        let said = match serde_json::from_str::<Said>(&text) {
          Ok(said) => said,
          Err(error) => {
            tracing::warn!(%error, "the browser said something that is no answer and no event");
            continue;
          }
        };
        if let Some((method, answer)) = said.id.and_then(|id| waiting.remove(&id)) {
          let _ = answer.send(match said.error {
            Some(fault) => Err(CallError::Refused { method, message: fault.message }),
            None => Ok(said.result.unwrap_or_default()),
          });
        } else if let (Some(method), Some(session)) = (said.method, said.session_id)
          && let Some(to) = listening.get(&session)
        {
          let _ = to.send(Event { method, params: said.params });
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use tokio::net::TcpListener;
  use tokio_tungstenite::accept_async;

  use super::*;

  /// A connection, and the other end of it.
  async fn pair() -> (Devtools, WebSocketStream<TcpStream>) {
    let place = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = place.local_addr().unwrap().port();
    let accept = async { accept_async(place.accept().await.unwrap().0).await.unwrap() };
    let (devtools, browser) = tokio::join!(Devtools::connect(port, "/devtools/browser/1"), accept);
    (devtools.unwrap(), browser)
  }

  async fn heard(browser: &mut WebSocketStream<TcpStream>) -> Value {
    let message = browser.next().await.unwrap().unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
  }

  #[tokio::test]
  async fn web_devtools_answers_find_their_calls() {
    let (devtools, mut browser) = pair().await;
    let first = devtools.call(None, "Browser.getVersion", json!({}));
    let second = devtools.call(Some("S"), "Page.enable", json!({"a": 1}));
    let mut events = devtools.listen("S");
    assert_eq!(
      heard(&mut browser).await,
      json!({"id": 1, "method": "Browser.getVersion", "params": {}})
    );
    assert_eq!(
      heard(&mut browser).await,
      json!({"id": 2, "method": "Page.enable", "params": {"a": 1}, "sessionId": "S"})
    );
    // In another order, with an event that nobody waits for, something that is no JSON, and fields that are new.
    for said in [
      r#"{"method": "Target.targetCreated", "params": {}}"#,
      "what is this",
      r#"{"method": "Page.loadEventFired", "params": {"n": 1}, "sessionId": "other"}"#,
      r#"{"method": "Page.loadEventFired", "params": {"n": 2}, "sessionId": "S", "new": []}"#,
      r#"{"id": 2, "error": {"code": -32000, "message": "Not allowed"}, "sessionId": "S"}"#,
      r#"{"id": 1, "result": {"product": "Edg"}}"#,
    ] {
      browser.send(Message::text(said)).await.unwrap();
    }
    assert_eq!(first.await.unwrap(), json!({"product": "Edg"}));
    let refused = second.await.unwrap_err();
    assert_eq!(refused.to_string(), "the browser refused `Page.enable`: Not allowed");
    let event = events.recv().await.unwrap();
    assert_eq!(
      (event.method.as_str(), &event.params["n"]),
      ("Page.loadEventFired", &json!(2))
    );
  }

  #[tokio::test]
  async fn web_devtools_nobody_waits_for_a_browser_that_is_gone() {
    let (devtools, browser) = pair().await;
    let open = devtools.call(None, "Browser.getVersion", json!({}));
    let mut events = devtools.listen("S");
    drop(browser);
    assert!(matches!(open.await, Err(CallError::Gone)));
    assert!(events.recv().await.is_none());
    devtools.gone().await;
    let late = devtools.call(None, "Browser.getVersion", json!({})).await;
    assert!(matches!(late, Err(CallError::Gone)));
  }
}
