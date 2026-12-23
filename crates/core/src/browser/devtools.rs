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

use crate::halves;

/// The browser says a thing in one piece, and writes a letter like `ж` as six. The longest we ask for is what a page shows,
/// with 3 million letters at most. A page can make events of any length, by sending as much to its server.
const LONGEST_MESSAGE: usize = 32 * 1024 * 1024;
/// Of a message that is too long, for as long as it goes by.
const PIECE: usize = 64 * 1024;

#[derive(Clone, Debug, thiserror::Error)]
pub enum CallError {
  #[error("the browser refused `{method}`: {message}")]
  Refused { method: &'static str, message: String },
  #[error("the browser's answer to `{method}` is too long to be read")]
  TooLong { method: &'static str },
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

  pub fn is_gone(&self) -> bool {
    self.gone.is_cancelled()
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

enum Heard {
  /// Without its zero.
  Message(Vec<u8>),
  /// Passed over. The number is there if it was an answer.
  TooLong(Option<u64>),
}

struct Ear<R> {
  from: BufReader<R>,
  /// What has come of the next message.
  message: Vec<u8>,
  /// Set while the rest of one that is too long goes by.
  too_long: Option<Option<u64>>,
}

impl<R: AsyncRead + Unpin> Ear<R> {
  /// `None` when nothing comes any more. Whoever stops waiting in the middle of a message loses nothing of it.
  async fn next(&mut self) -> Option<Heard> {
    loop {
      let most = if self.too_long.is_some() {
        PIECE
      } else {
        LONGEST_MESSAGE
      };
      let mut from = (&mut self.from).take((most - self.message.len()) as u64);
      let Ok(1..) = from.read_until(0, &mut self.message).await else {
        return None;
      };
      let ends = self.message.pop_if(|last| *last == 0).is_some();
      if !ends && self.message.len() < most {
        // Nothing comes any more, which the next look tells.
        continue;
      }
      let message = std::mem::take(&mut self.message);
      match (self.too_long.take(), ends) {
        (None, true) => return Some(Heard::Message(message)),
        (Some(number), true) => return Some(Heard::TooLong(number)),
        (None, false) => self.too_long = Some(number(&message)),
        (passed, false) => self.too_long = passed,
      }
    }
  }
}

/// Of an answer, from its begin. Edge 159 writes it first.
fn number(begin: &[u8]) -> Option<u64> {
  let rest = begin.strip_prefix(br#"{"id":"#)?;
  let digits = rest.iter().take_while(|letter| letter.is_ascii_digit()).count();
  std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()
}

async fn serve(
  mut to: impl AsyncWrite + Unpin,
  from: impl AsyncRead + Unpin,
  mut orders: mpsc::UnboundedReceiver<Order>,
) {
  let mut ear = Ear {
    from: BufReader::new(from),
    message: Vec::new(),
    too_long: None,
  };
  let mut waiting = HashMap::<u64, (&'static str, oneshot::Sender<_>)>::new();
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
      heard = ear.next() => {
        let message = match heard {
          None => return,
          Some(Heard::Message(message)) => message,
          Some(Heard::TooLong(number)) => {
            if let Some((method, answer)) = number.and_then(|number| waiting.remove(&number)) {
              let _ = answer.send(Err(CallError::TooLong { method }));
            }
            continue;
          }
        };
        // Edge 159 writes half an emoji as the page has it. Pages cut their texts like that.
        let said = match halves::read::<Said>(&message) {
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
  use std::time::Duration;

  use tokio::io::DuplexStream;
  use tokio::time::timeout;

  use super::*;

  /// The browser's side: what it hears, and what it says into.
  type Browser = (BufReader<DuplexStream>, DuplexStream);

  fn pair() -> (Devtools, Browser) {
    // So small that nothing arrives in one piece.
    pair_of(7)
  }

  fn pair_of(size: usize) -> (Devtools, Browser) {
    let ((to, hears), (says, from)) = (tokio::io::duplex(size), tokio::io::duplex(size));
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
  async fn web_devtools_half_an_emoji_costs_no_answer() {
    let (devtools, mut browser) = pair();
    let title = devtools.call(Some("S"), "Runtime.evaluate", json!({}));
    let mut events = devtools.listen("S");
    heard(&mut browser).await;
    for said in [
      r#"{"method": "Page.javascriptDialogOpening", "params": {"message": "\ud83d"}, "sessionId": "S"}"#,
      r#"{"id": 1, "result": {"value": "a \ud83d"}, "sessionId": "S"}"#,
    ] {
      browser.1.write_all(said.as_bytes()).await.unwrap();
      browser.1.write_all(&[0]).await.unwrap();
    }
    let title = timeout(Duration::from_secs(10), title).await.unwrap();
    assert_eq!(title.unwrap(), json!({"value": "a \u{fffd}"}));
    assert_eq!(events.recv().await.unwrap().params, json!({"message": "\u{fffd}"}));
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
  async fn web_devtools_what_is_too_long_goes_by() {
    let (devtools, mut browser) = pair_of(1024 * 1024);
    let long = devtools.call(None, "Runtime.evaluate", json!({}));
    let next = devtools.call(None, "Browser.getVersion", json!({}));
    let mut events = devtools.listen("S");
    heard(&mut browser).await;
    heard(&mut browser).await;
    let with = |begin: &str, length: usize, end: &str| {
      let filled = length - begin.len() - end.len();
      [begin.as_bytes(), &vec![b'a'; filled], end.as_bytes(), &[0]].concat()
    };
    let event = r#"{"method":"Network.webSocketFrameSent","sessionId":"S","params":{"data":""#;
    for said in [
      with(event, LONGEST_MESSAGE, r#""}}"#),
      with(event, 2 * LONGEST_MESSAGE + 7, r#""}}"#),
      with(r#"{"id":1,"result":{"value":""#, LONGEST_MESSAGE + 1, r#""}}"#),
      with(event, LONGEST_MESSAGE - 1, r#""}}"#),
      br#"{"id":2,"result":7}"#.to_vec(),
      vec![0],
    ] {
      browser.1.write_all(&said).await.unwrap();
    }
    let error = long.await.unwrap_err();
    assert_eq!(
      error.to_string(),
      "the browser's answer to `Runtime.evaluate` is too long to be read"
    );
    assert_eq!(next.await.unwrap(), json!(7));
    // Of the three events only the last one was short enough.
    drop(devtools);
    let event = events.recv().await.unwrap();
    assert!(event.params["data"].as_str().unwrap().len() > LONGEST_MESSAGE - 100);
    assert!(events.recv().await.is_none());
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
