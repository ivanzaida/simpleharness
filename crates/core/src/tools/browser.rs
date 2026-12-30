use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::browser::Browser;
use crate::prompts;

mod calls;
mod guard;
mod pages;
mod run;
mod shown;

use pages::Pages;
pub use shown::Pane;

const NAME: &str = "browser";
const LONGEST_CODE: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  code: String,
}

pub struct UseBrowser(Arc<Pages>);

impl UseBrowser {
  /// As long as the chat works, no page is closed.
  pub fn new(browser: Arc<Browser>, pane: Pane, chat_works: impl Fn() -> bool + Send + Sync + 'static) -> Self {
    Self::with(browser, pane, pages::IDLE, pages::LIMIT_OF_A_SCRIPT, chat_works)
  }

  pub fn with(
    browser: Arc<Browser>,
    pane: Pane,
    idle: Duration,
    limit: Duration,
    chat_works: impl Fn() -> bool + Send + Sync + 'static,
  ) -> Self {
    Self(Pages::new(browser, pane, idle, limit, chat_works))
  }

  pub(crate) fn forget(&self, helpers: &[u32]) {
    self.0.forget(helpers);
  }
}

/// The lines keep their numbers.
fn without_fence(code: String) -> String {
  let fenced = code
    .trim_end()
    .strip_suffix("```")
    .and_then(|code| code.trim_start().strip_prefix("```"));
  match fenced.and_then(|code| code.split_once('\n')) {
    Some((_, inside)) => format!("\n{inside}"),
    None => code,
  }
}

impl Tool for UseBrowser {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      NAME,
      prompt!("tools/browser"),
      json!({
        "type": "object",
        "properties": {
          "code": {"type": "string"},
        },
        "required": ["code"],
        "additionalProperties": false,
      }),
    )
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { code } = arguments(call.arguments)?;
    let code = without_fence(code);
    if code.trim().is_empty() {
      return Err("The `code` is empty. Begin with `await page.goto(...)` and `show(await page.look())`.".into());
    }
    if code.len() > LONGEST_CODE {
      return Err(format!(
        "The `code` has {} KB, and {} KB is the most. Nothing was run. Do it in several calls: the page stays open \
         between them. Data for a page goes into a file for `page.setInputFiles`.",
        code.len().div_ceil(1024),
        LONGEST_CODE / 1024
      ));
    }
    let pages = self.0.clone();
    Ok(Plan {
      // Which sites it opens is known only once it does.
      needs: Vec::new(),
      act: Act::asking(async move |asks| pages.run(code, asks).await),
    })
  }
}
