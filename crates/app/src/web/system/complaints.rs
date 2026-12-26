use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use lurq::core::Effect;
use lurq_browser::WebPage;
use serde_json::{Value, json};

use crate::web::agent::hands::Hands;

const LONGEST_ADDRESS: usize = 200;

fn now() -> u64 {
  let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
  u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// Only while agents may be in the page: a site can tell that somebody listens, and some keep such a visitor out.
#[must_use = "it holds only as long as this is kept"]
pub fn are_heard(page: &WebPage, hands: &Arc<Hands>) -> Effect {
  let since = Arc::new(AtomicU64::new(u64::MAX));
  for event in ["Runtime.consoleAPICalled", "Runtime.exceptionThrown", "Log.entryAdded"] {
    let (hands, since) = (hands.clone(), since.clone());
    page.on_cdp(event, move |said| {
      let at = said["timestamp"].as_f64().or(said["entry"]["timestamp"].as_f64());
      // As soon as it listens it is told all that was said before as well.
      if at.is_some_and(|at| at >= since.load(Ordering::Relaxed) as f64)
        && let Some(text) = complaint(event, &said)
      {
        hands.complains(&text);
      }
    });
  }
  let (page, is_shared) = (page.clone(), hands.shown().is_shared.clone());
  Effect::new(move || match is_shared.get() {
    true => {
      since.store(now(), Ordering::Relaxed);
      begins(&page);
    }
    false => {
      since.store(u64::MAX, Ordering::Relaxed);
      for domain in ["Runtime.disable", "Log.disable"] {
        drop(page.cdp(domain, json!({})));
      }
    }
  })
}

pub fn begins(page: &WebPage) {
  for domain in ["Runtime.enable", "Log.enable"] {
    drop(page.cdp(domain, json!({})));
  }
}

fn complaint(event: &str, said: &Value) -> Option<String> {
  match event {
    "Runtime.consoleAPICalled" => {
      let is_error = matches!(said["type"].as_str(), Some("error" | "assert"));
      let words = said["args"].as_array().into_iter().flatten().map(argument);
      is_error.then(|| words.collect::<Vec<_>>().join(" "))
    }
    "Runtime.exceptionThrown" => {
      let wrong = &said["exceptionDetails"];
      let thrown = wrong["exception"]["description"].as_str();
      let thrown = thrown.map_or_else(
        || argument(&wrong["exception"]),
        |thrown| thrown.lines().next().unwrap_or_default().into(),
      );
      let begins = match wrong["text"].as_str() {
        Some(text) if text.contains("in promise") => "Uncaught in a promise",
        _ => "Uncaught",
      };
      Some(format!("{begins}: {thrown}{}", place(wrong)))
    }
    _ => {
      let entry = &said["entry"];
      let address = entry["url"].as_str().unwrap_or_default();
      // Every browser asks for it, whether the page has one or not.
      let is_told = entry["level"] == "error" && !address.ends_with("/favicon.ico");
      let text = entry["text"].as_str().unwrap_or_default();
      is_told.then(|| match address {
        "" => text.to_owned(),
        address => format!("{text} ({})", cut(address)),
      })
    }
  }
}

fn argument(value: &Value) -> String {
  let described = || value["description"].as_str().or(value["unserializableValue"].as_str());
  match &value["value"] {
    Value::String(text) => text.clone(),
    Value::Null => described().or(value["type"].as_str()).unwrap_or("undefined").to_owned(),
    other => other.to_string(),
  }
}

fn place(wrong: &Value) -> String {
  let first = &wrong["stackTrace"]["callFrames"][0]["url"];
  let own = wrong["url"].as_str().filter(|own| !own.is_empty());
  match (own.or(first.as_str()), wrong["lineNumber"].as_u64()) {
    (Some(address), Some(line)) if !address.is_empty() => format!(" ({}:{})", cut(address), line + 1),
    _ => String::new(),
  }
}

fn cut(address: &str) -> String {
  match address.char_indices().nth(LONGEST_ADDRESS) {
    Some((end, _)) => format!("{}...", &address[..end]),
    None => address.to_owned(),
  }
}
