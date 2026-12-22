//! The browser's DevTools protocol: calls with a number, their answers, and events. Over a pipe each is a piece of JSON with
//! a zero byte after it.
//!
//! Described at chromedevtools.github.io/devtools-protocol. Checked against what Edge 159.0.4402.72 says of itself.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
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

/// The connection to a browser. Dropping it ends the connection, and the browser then ends itself.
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
  /// What is written into `to`, the browser reads; `from` is what it says.
  pub fn on(to: impl AsyncWrite + Unpin + Send + 'static, from: impl AsyncRead + Unpin + Send + 'static) -> Self {
    let (orders, taken) = mpsc::unbounded_channel();
    let gone = CancellationToken::new();
    let (over, end) = (gone.clone().drop_guard(), gone.clone());
    Self {
      orders,
      gone,
      _work: AbortOnDropHandle::new(tokio::spawn(async move {
        tokio::select! {
          () = end.cancelled() => {}
          () = serve(to, from, taken) => {}
        }
        drop(over);
      })),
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

  /// For when the browser is known to be gone. Another program can hold its end of the pipe, which then says nothing.
  pub fn end(&self) {
    self.gone.cancel();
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
  mut to: impl AsyncWrite + Unpin,
  from: impl AsyncRead + Unpin,
  mut orders: mpsc::UnboundedReceiver<Order>,
) {
  let mut from = BufReader::new(from);
  // What has come of the next message. It stays here when something else is done in between.
  let mut message = Vec::new();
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
          let mut call = call.to_string().into_bytes();
          call.push(0);
          if let Err(error) = to.write_all(&call).await {
            tracing::debug!(%error, "the browser takes no more calls");
            return;
          }
        }
      },
      read = async { (&mut from).take((LONGEST_MESSAGE - message.len()) as u64).read_until(0, &mut message).await } => {
        // Without the zero it is over in the middle, or longer than anything we ask for.
        if read.is_err() || message.pop() != Some(0) {
          return;
        }
        let said = match serde_json::from_slice::<Said>(&std::mem::take(&mut message)) {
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
  use tokio::io::DuplexStream;

  use super::*;

  /// The browser's side: what it hears, and what it says into.
  type Browser = (BufReader<DuplexStream>, DuplexStream);

  fn pair() -> (Devtools, Browser) {
    // So small that nothing arrives in one piece.
    let ((to, hears), (says, from)) = (tokio::io::duplex(7), tokio::io::duplex(7));
    (Devtools::on(to, from), (BufReader::new(hears), says))
  }

  async fn heard(browser: &mut Browser) -> Value {
    let mut message = Vec::new();
    browser.0.read_until(0, &mut message).await.unwrap();
    assert_eq!(message.pop(), Some(0));
    serde_json::from_slice(&message).unwrap()
  }

  #[tokio::test]
  async fn web_devtools_answers_find_their_calls() {
    let (devtools, mut browser) = pair();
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
      browser.1.write_all(said.as_bytes()).await.unwrap();
      browser.1.write_all(&[0]).await.unwrap();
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
    let (devtools, browser) = pair();
    let open = devtools.call(None, "Browser.getVersion", json!({}));
    let mut events = devtools.listen("S");
    drop(browser);
    assert!(matches!(open.await, Err(CallError::Gone)));
    assert!(events.recv().await.is_none());
    devtools.gone().await;
    let late = devtools.call(None, "Browser.getVersion", json!({})).await;
    assert!(matches!(late, Err(CallError::Gone)));
  }
  #[tokio::test]
  async fn web_devtools_end_although_somebody_holds_the_pipe() {
    let (devtools, _browser) = pair();
    let open = devtools.call(None, "Browser.getVersion", json!({}));
    devtools.end();
    assert!(matches!(open.await, Err(CallError::Gone)));
    devtools.gone().await;
  }

  #[tokio::test]
  async fn web_devtools_an_order_in_the_middle_of_a_message_costs_nothing() {
    let (devtools, mut browser) = pair();
    let first = devtools.call(None, "Browser.getVersion", json!({}));
    heard(&mut browser).await;
    browser.1.write_all(br#"{"id": 1, "result""#).await.unwrap();
    let second = devtools.call(None, "Target.getTargets", json!({}));
    heard(&mut browser).await;
    browser
      .1
      .write_all(b": {}}\0{\"id\": 2, \"result\": 7}\0")
      .await
      .unwrap();
    assert_eq!((first.await.unwrap(), second.await.unwrap()), (json!({}), json!(7)));
  }
}
