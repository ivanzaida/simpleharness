//! `codex login` opens the browser as a child of its own, so the person's browser would close when they are done. It
//! also signs the old account out before the new one is there.

use serde::Deserialize;
use serde_json::json;
use simpleharness_link::told;
use tokio::time::timeout;

use super::{PATIENCE, Why, shortened, why};
use crate::agent::{AgentError, Browser, ToolAccess};
use crate::process::Launch;

const GREETING: u64 = 1;
const SIGN_IN: u64 = 2;

pub async fn sign_in(launch: Launch, browser: &Browser) -> Result<(), AgentError> {
  // OpenAI hears this name.
  let client = json!({"name": ToolAccess::SERVER, "version": env!("CARGO_PKG_VERSION")});
  let requests = [
    json!({"id": GREETING, "method": "initialize", "params": {"clientInfo": client}}),
    json!({"method": "initialized"}),
    json!({"id": SIGN_IN, "method": "account/login/start", "params": {"type": "chatgpt"}}),
  ];
  let requests: String = requests.iter().map(|request| format!("{request}\n")).collect();
  let mut running = launch.input(requests).keep_input_open().start()?;

  let mut is_shown = false;
  loop {
    let line = if is_shown {
      // Now it waits for a person. Codex gives up by itself after ten minutes.
      running.next_line().await
    } else {
      timeout(PATIENCE, running.next_line())
        .await
        .map_err(|_| AgentError::Failed(told!("codex.sign_in_not_begun")))?
    };
    let Some(line) = line? else {
      let exit = running.finish().await;
      return Err(failed(why(&exit, None)));
    };
    let Ok(message) = serde_json::from_str::<Message>(&line) else {
      // Not the line itself: it can hold an address that is good for signing in.
      tracing::debug!(length = line.len(), "skipped a message of Codex");
      continue;
    };
    match message {
      Message {
        id: Some(_),
        error: Some(error),
        ..
      } => return Err(failed(Why::Said(shortened(&error.message)))),
      Message {
        id: Some(SIGN_IN),
        result: Some(Started {
          auth_url: Some(address),
        }),
        ..
      } if !is_shown => {
        is_shown = true;
        let shown = browser.show(address).await;
        shown.map_err(|error| AgentError::Failed(told!("codex.no_browser", why = &error)))?;
      }
      // The account is saved by now, and the app server would go on for ever.
      Message {
        method: Some(method),
        params: Some(outcome),
        ..
      } if method == "account/login/completed" => {
        return match outcome {
          Outcome { success: true, .. } => Ok(()),
          // If the page gave a reason, Codex tells that and leaves out the code.
          Outcome { error: Some(why), .. } if why.ends_with(": access_denied") => {
            Err(AgentError::Failed(told!("codex.you_refused")))
          }
          Outcome { error, .. } => Err(failed(error.map_or(Why::Unknown, |why| Why::Said(shortened(&why))))),
        };
      }
      _ => {}
    }
  }
}

fn failed(why: Why) -> AgentError {
  AgentError::Failed(match why {
    Why::Said(why) => told!("codex.not_signed_in_because", why),
    Why::Code(code) => told!("codex.not_signed_in_code", code),
    Why::Unknown => told!("codex.not_signed_in"),
  })
}

#[derive(Deserialize)]
struct Message {
  id: Option<u64>,
  #[serde(default)]
  result: Option<Started>,
  #[serde(default)]
  error: Option<Refusal>,
  method: Option<String>,
  #[serde(default)]
  params: Option<Outcome>,
}

#[derive(Deserialize)]
struct Started {
  #[serde(rename = "authUrl")]
  auth_url: Option<String>,
}

#[derive(Deserialize)]
struct Refusal {
  message: String,
}

#[derive(Deserialize)]
struct Outcome {
  #[serde(default)]
  success: bool,
  #[serde(default)]
  error: Option<String>,
}
