use std::collections::VecDeque;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::context::{Context, Opened, text};
use super::devtools::{CallError, Event};
use super::{Browser, BrowserError, Lease};

const BEGIN: &str = include_str!("script.js");
const FILE: &str = "script.js";
const WORLD: &str = "script";
const WAY_OUT: &str = "harness";
/// The head of a function takes two lines when the browser makes it of a text.
const LINES_BEFORE: u32 = 2;
/// An answer as a whole is no longer, so what is behind this is never seen.
const LONGEST_SHOWN: usize = 40_000;
const MOST_CALLS: usize = 1_000;

/// Dropping it ends the script, whatever that does.
pub struct Script {
  /// The script cannot find it.
  inside: String,
  session: String,
  events: mpsc::UnboundedReceiver<Event>,
  /// Called without waiting for the one before.
  calls: VecDeque<Said>,
  is_unanswered: bool,
  _context: Context,
  lease: Lease,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Said {
  Call {
    call: u64,
    /// `None` for one of `browser`.
    page: Option<u64>,
    name: String,
    args: Vec<Value>,
    line: Option<u32>,
  },
  Show {
    /// Its turn in the answer: what is waited for comes later.
    show: u64,
    text: String,
    cut: bool,
  },
  Took {
    took: u64,
    upto: u64,
  },
  Failed {
    /// The call whose fault it was, if it is one of ours.
    failed: Option<u64>,
    text: String,
    line: Option<u32>,
  },
  Done {
    done: bool,
  },
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum Wrong {
  #[error("{text}")]
  Syntax { line: Option<u32>, text: String },
  #[error("{0}")]
  Browser(String),
}

impl From<BrowserError> for Wrong {
  fn from(error: BrowserError) -> Self {
    Self::Browser(error.to_string())
  }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct NewProblem {
  pub page: u64,
  pub number: u64,
  pub text: String,
}

impl Script {
  pub async fn open(browser: &Browser) -> Result<Self, BrowserError> {
    let lease = browser.lease().await?;
    let devtools = lease.devtools().clone();
    let opened = async {
      let context = Context::open(&devtools, lease.0.nowhere.port()).await?;
      let Opened { target, session } = context.page().await?;
      let events = devtools.listen(&session);
      let call = |method, params| devtools.call(Some(&session), method, params);
      call("Inspector.enable", json!({})).await?;
      call("Runtime.enable", json!({})).await?;
      let world = json!({"frameId": target, "worldName": WORLD});
      let world = call("Page.createIsolatedWorld", world).await?["executionContextId"].take();
      // Given by the name of the world, the frames that the script makes would have it too.
      let way_out = json!({"name": WAY_OUT, "executionContextId": world});
      call("Runtime.addBinding", way_out).await?;
      let begin = json!({
        "expression": format!("({BEGIN})({LONGEST_SHOWN}, {}, {LINES_BEFORE})", json!(FILE)),
        "contextId": world,
      });
      let inside = call("Runtime.evaluate", begin).await?;
      Ok(Self {
        inside: text(&inside["result"], "objectId"),
        session: session.clone(),
        events,
        calls: VecDeque::new(),
        is_unanswered: false,
        _context: context,
        lease,
      })
    };
    browser.answers(&devtools, opened).await
  }

  /// The first of `pages` is the script's `page`.
  pub async fn start(&self, browser: &Browser, code: &str, pages: &[u64]) -> Result<(), Wrong> {
    let make = "function (code) { return this.make(code); }";
    let made = async { Ok::<_, BrowserError>(self.inside(make, [json!({"value": code})]).await?) };
    let made = browser.answers(self.lease.devtools(), made).await?;
    if let Some(wrong) = made.get("exceptionDetails") {
      let last = code.lines().count().max(1) as u64;
      let line = wrong["lineNumber"].as_u64();
      // The browser counts from 0 here.
      let line = line.map(|line| (line + 1).saturating_sub(LINES_BEFORE.into()).clamp(1, last) as u32);
      return Err(Wrong::Syntax {
        line,
        text: first_line(&wrong["exception"]["description"]),
      });
    }
    let made = json!({"objectId": made["result"]["objectId"]});
    let start = "function (script, pages) { this.start(script, pages); }";
    // Nobody waits for it: a script that never lets go of the page would keep us here.
    drop(self.inside(start, [made, json!({"value": pages})]));
    Ok(())
  }

  /// One call at a time: the next one comes after [`Script::goes_on`]. It can be dropped and called again without losing
  /// anything.
  pub async fn next(&mut self) -> Result<Said, BrowserError> {
    loop {
      let event = match self.events.try_recv() {
        Ok(event) => event,
        Err(_) if !self.is_unanswered && !self.calls.is_empty() => {
          self.is_unanswered = true;
          return Ok(self.calls.pop_front().expect("looked above"));
        }
        Err(_) => self.events.recv().await.ok_or(BrowserError::Gone)?,
      };
      match self.said(&event) {
        Some(call @ Said::Call { .. }) if self.calls.len() < MOST_CALLS => self.calls.push_back(call),
        Some(Said::Call { .. }) => return Ok(broke("it calls without end and waits for nothing")),
        Some(said) => return Ok(said),
        None => {}
      }
    }
  }

  /// The answer to the last call has arrived, and all that the script did with it.
  pub fn goes_on(&mut self) {
    self.is_unanswered = false;
  }

  fn said(&self, Event { method, params }: &Event) -> Option<Said> {
    match method.as_str() {
      "Runtime.bindingCalled" => {
        let said = serde_json::from_str(params["payload"].as_str().unwrap_or_default());
        said
          .inspect_err(|error| tracing::warn!(%error, "a script said something that nobody knows"))
          .ok()
      }
      // The second one if it was Windows that gave it no more.
      "Inspector.targetCrashed" | "Inspector.detached" => Some(broke("it needed more memory than it may have")),
      _ => None,
    }
  }

  /// `answer` is an argument as the browser takes it. The script has gone on by the time that this is over, as far as it
  /// could without another answer.
  pub fn answer(
    &self,
    call: u64,
    answer: Result<Value, String>,
    new: &[NewProblem],
  ) -> impl Future<Output = Result<(), BrowserError>> + Send + use<> {
    let (value, fault) = match answer {
      Ok(value) => (value, Value::Null),
      Err(fault) => (json!({}), fault.into()),
    };
    let answer = "function (...answer) { return this.answer(...answer); }";
    let arguments = [
      json!({"value": call}),
      json!({"value": fault}),
      value,
      json!({"value": new}),
    ];
    let answered = self.inside(answer, arguments);
    async { Ok(answered.await.map(drop)?) }
  }

  fn inside<const N: usize>(
    &self,
    function: &str,
    arguments: [Value; N],
  ) -> impl Future<Output = Result<Value, CallError>> + Send + use<N> {
    let call = json!({
      "functionDeclaration": function,
      "objectId": self.inside,
      "arguments": arguments.as_slice(),
      "awaitPromise": true,
    });
    self.call("Runtime.callFunctionOn", call)
  }

  fn call(&self, method: &'static str, params: Value) -> impl Future<Output = Result<Value, CallError>> + Send + use<> {
    self.lease.devtools().call(Some(&self.session), method, params)
  }
}

fn broke(why: &str) -> Said {
  Said::Failed {
    failed: None,
    text: why.into(),
    line: None,
  }
}

/// The others are the places where it happened, by names that are ours.
fn first_line(description: &Value) -> String {
  let description = description.as_str().unwrap_or("it cannot be read");
  description.lines().next().unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;
  use std::time::Duration;

  use tempfile::TempDir;
  use tokio::io::AsyncReadExt;
  use tokio::net::TcpListener;
  use tokio::time::timeout;

  use super::*;
  use crate::browser::Options;

  const LONG: Duration = Duration::from_secs(30);

  fn browser() -> (TempDir, Arc<Browser>) {
    let place = tempfile::tempdir().unwrap();
    let options = Options {
      profiles: place.path().into(),
      ..Options::default()
    };
    (place, Browser::with(options))
  }

  struct Played {
    shown: Vec<(u64, String)>,
    calls: Vec<String>,
    end: Said,
  }

  impl Played {
    fn shown(&self) -> Vec<&str> {
      let mut shown: Vec<_> = self.shown.iter().collect();
      shown.sort();
      shown.iter().map(|(_, text)| text.as_str()).collect()
    }
  }

  async fn play(browser: &Browser, code: &str) -> Played {
    let mut script = Script::open(browser).await.unwrap();
    script.start(browser, code, &[7]).await.unwrap();
    let (mut shown, mut calls) = (Vec::new(), Vec::new());
    loop {
      match timeout(LONG, script.next()).await.expect("it goes on").unwrap() {
        Said::Call {
          call,
          page,
          name,
          args,
          line,
        } => {
          let place = page.map_or_else(|| "browser".into(), |page| page.to_string());
          calls.push(format!("{}: {place}.{name} {}", line.unwrap(), json!(args)));
          let answer = match name.as_str() {
            "click" => Err("it broke".into()),
            "newPage" => Ok(json!({"value": 8})),
            "show" => Ok(json!({"value": {"id": 9, "address": "http://localhost/", "title": "Mine"}})),
            "shown" => Ok(
              json!({"value": [{"id": 9, "address": "http://localhost/", "title": "Mine"}, {"id": 10, "address": "http://a/"}]}),
            ),
            "waitForURL" => Ok(json!({"value": {"address": format!("http://localhost/{}", calls.len())}})),
            _ => Ok(json!({"value": name})),
          };
          let new = NewProblem {
            page: 7,
            number: 3,
            text: "a problem".into(),
          };
          let new = if name == "look" { vec![new] } else { Vec::new() };
          script.answer(call, answer, &new).await.unwrap();
          script.goes_on();
        }
        Said::Show { show, text, cut } => {
          assert!(!cut);
          shown.push((show, text));
        }
        Said::Took { took, upto } => calls.push(format!("took {took} {upto}")),
        end => return Played { shown, calls, end },
      }
    }
  }

  fn failed(line: u32, text: &str) -> Said {
    Said::Failed {
      failed: None,
      text: text.into(),
      line: Some(line),
    }
  }

  const DONE: Said = Said::Done { done: true };

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_script_says_and_calls_in_its_order() {
    let (_place, browser) = browser();
    let code = r##"
show("one", page.look());
await page.fill("#a", "Ada", { timeout: 1 });
show(page.problems(), page.problems());
const other = await browser.newPage();
await other.mouse.wheel(0, 600);
await page.evaluate((a) => a + 1, 4); await page.evaluate("1 + 1");
await page.screenshot({ fullPage: true });
await page.waitForURL("**/10");
page.press("Enter"); page.press("Tab");
console.log({ a: [1] }, undefined, new Error("mine"), browser.pages().length);
await other.close();
show(browser.pages().length)
// the end"##;
    let played = play(&browser, code).await;
    assert_eq!(played.end, DONE);
    assert_eq!(
      played.shown(),
      [
        "one",
        "look",
        "[\n  \"a problem\"\n]",
        "[]",
        "{\n  \"a\": [\n    1\n  ]\n}",
        "undefined",
        "Error: mine",
        "2",
        "1"
      ]
    );
    assert_eq!(
      played.calls,
      [
        "2: 7.look []",
        r##"3: 7.fill ["#a","Ada",{"timeout":1}]"##,
        "took 7 3",
        "5: browser.newPage []",
        "6: 8.wheel [0,600]",
        r#"7: 7.evaluate [{"function":"(a) => a + 1"},4]"#,
        r#"7: 7.evaluate [{"expression":"1 + 1"}]"#,
        r#"8: 7.screenshot [5,{"fullPage":true}]"#,
        r#"9: 7.waitForURL ["**/10",{},null]"#,
        r#"9: 7.waitForURL ["**/10",{},{"address":"http://localhost/9"}]"#,
        r#"9: 7.waitForURL ["**/10",{},{"address":"http://localhost/10","fits":true}]"#,
        r#"10: 7.press ["Enter"]"#,
        r#"10: 7.press ["Tab"]"#,
        "12: 8.close []",
      ]
    );
  }

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_script_uses_pages_beside_the_chat() {
    let (_place, browser) = browser();
    let code = r##"const mine = await browser.show("http://localhost");
show(await mine.look(), mine.problems());
await mine.fill("text=Name", "Ada"); await mine.press(3, "Enter");
await mine.mouse.wheel(0, 600);
await mine.screenshot();
await mine.waitForURL("**/9");
show(await mine.ask("Please sign in."));
show(await browser.shown(), browser.pages().length);
await (await browser.shown())[1].close();"##;
    let played = play(&browser, code).await;
    assert_eq!(played.end, DONE);
    assert_eq!(
      played.shown(),
      [
        "look",
        "problems",
        "ask",
        "[\n  {\n    \"address\": \"http://localhost/\",\n    \"title\": \"Mine\"\n  },\n  {\n    \"address\": \"http://a/\"\n  }\n]",
        "1",
      ]
    );
    assert_eq!(
      played.calls,
      [
        r#"1: browser.show ["http://localhost"]"#,
        "2: 9.look []",
        "2: 9.problems []",
        r#"3: 9.fill ["text=Name","Ada"]"#,
        r#"3: 9.press [3,"Enter"]"#,
        "4: 9.wheel [0,600]",
        "5: 9.screenshot [3]",
        r#"6: 9.waitForURL ["**/9",{},null]"#,
        r#"6: 9.waitForURL ["**/9",{},{"address":"http://localhost/8"}]"#,
        r#"6: 9.waitForURL ["**/9",{},{"address":"http://localhost/9","fits":true}]"#,
        r#"7: 9.ask ["Please sign in."]"#,
        "8: browser.shown []",
        "9: browser.shown []",
        "9: 10.close []",
      ]
    );
  }

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_script_ends_at_what_fails() {
    let (_place, browser) = browser();
    let ours = |line| Said::Failed {
      failed: Some(1),
      text: "Error: it broke".into(),
      line: Some(line),
    };
    let nowhere = Said::Failed {
      failed: None,
      text: "it threw a text".into(),
      line: None,
    };
    for (code, end, calls) in [
      ("await page.click(1);\nawait page.look();", ours(1), 1),
      ("\npage.click(1);\npage.look();", ours(2), 1),
      ("page.click(1).then(() => page.look());", ours(1), 1),
      ("try { await page.click(1); } catch { await page.look(); }", DONE, 2),
      (
        "await page.look();\nnobody();",
        failed(2, "ReferenceError: nobody is not defined"),
        1,
      ),
      (
        "const a = () => {\n  throw new Error('no');\n};\na();",
        failed(2, "Error: no"),
        0,
      ),
      ("throw 'a text'", nowhere, 0),
      (
        "await page.dblclick(3)",
        failed(
          1,
          "TypeError: There is no `page.dblclick` here. Take `page.click` twice. `page` has `goto`, `look`, `click`, \
           `fill`, `press`, `selectOption`, `hover`, `setInputFiles`, `waitForSelector`, `waitForTimeout`, \
           `setViewportSize`, `waitForURL`, `screenshot`, `evaluate`, `problems`, `close`, `mouse`.",
        ),
        0,
      ),
      (
        "const shown = await browser.show('http://localhost');\nawait shown.evaluate('1')",
        failed(
          2,
          "TypeError: There is no `shown.evaluate` here. No script of yours runs in a page that the user sees. Open the same \
           address with `page.goto`, and take `page.evaluate`. `shown` has `look`, `click`, `fill`, `press`, `selectOption`, \
           `waitForSelector`, `problems`, `ask`, `close`, `waitForURL`, `screenshot`, `mouse`.",
        ),
        1,
      ),
      (
        "const [shown] = await browser.shown();\nawait shown.getByText('Save')",
        failed(
          2,
          "TypeError: There is no `shown.getByText` here. A number from its `look()` goes straight into the function, or \
           `text=` with words that stand there, as in `shown.click(\"text=Save\")`. `shown` has `look`, `click`, `fill`, \
           `press`, `selectOption`, `waitForSelector`, `problems`, `ask`, `close`, `waitForURL`, `screenshot`, `mouse`.",
        ),
        1,
      ),
      (
        "const shown = await browser.show('http://localhost');\nawait shown.waitForLoadState()",
        failed(
          2,
          "TypeError: There is no `shown.waitForLoadState` here. `browser.show` and `shown.click` wait for that already. \
           `shown` has `look`, `click`, `fill`, `press`, `selectOption`, `waitForSelector`, `problems`, `ask`, `close`, \
           `waitForURL`, `screenshot`, `mouse`.",
        ),
        1,
      ),
      (
        "await browser.newContext()",
        failed(
          1,
          "TypeError: There is no `browser.newContext` here. Take `browser.newPage()`: each page has cookies of its own. \
           `browser` has `newPage`, `pages`, `show`, `shown`.",
        ),
        0,
      ),
      ("page.look = 1;", failed(1, "TypeError: `page.look` cannot be set."), 0),
      (
        "await page.evaluate('a', 1n)",
        failed(1, "TypeError: Do not know how to serialize a BigInt"),
        0,
      ),
    ] {
      let played = play(&browser, code).await;
      assert_eq!(played.end, end, "{code}");
      assert_eq!(played.calls.len(), calls, "{code}: {:?}", played.calls);
    }

    let script = Script::open(&browser).await.unwrap();
    for (code, line, text) in [
      ("show(1);\nshow(;\nshow(2);", 2, "SyntaxError: Unexpected token ';'"),
      ("if (true) {\n  show(1);", 2, "SyntaxError"),
      ("}); for (;;) {} (() => {", 1, "SyntaxError"),
      ("}); for (;;) {} (async function () {", 1, "SyntaxError"),
      ("}\nfor (;;) {}\n{", 2, "SyntaxError"),
    ] {
      let started = timeout(LONG, script.start(&browser, code, &[])).await.expect(code);
      let Err(Wrong::Syntax { line: at, text: said }) = started else {
        panic!("{code}");
      };
      assert_eq!(at, Some(line), "{code}: {said}");
      assert!(said.starts_with(text), "{code}: {said}");
    }
  }

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_script_has_no_way_out() {
    let (_place, browser) = browser();
    let service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = service.local_addr().unwrap().port();
    let code = r#"
const AT = "127.0.0.1:PORT";
const tries = {
  fetch: () => fetch(`http://${AT}/`, { mode: "no-cors" }),
  file: () => fetch("file:///C:/Windows/win.ini"),
  socket: () => new Promise((good, bad) => {
    const socket = new WebSocket(`ws://${AT}/`);
    socket.onopen = good; socket.onerror = () => bad("refused");
  }),
  module: () => import(`http://${AT}/a.js`),
  picture: () => { const picture = new Image(); picture.src = `http://${AT}/a.png`; return picture.decode(); },
  worker: () => new Promise((good, bad) => {
    const work = new Blob([`fetch("http://${AT}/", { mode: "no-cors" }).then(() => postMessage(1), () => postMessage(0))`]);
    const worker = new Worker(URL.createObjectURL(work));
    worker.onmessage = (said) => (said.data ? good() : bad("refused"));
    worker.onerror = () => bad("no worker");
  }),
  window: () => { if (!open(`http://${AT}/`)) throw "no window"; },
  clipboard: () => navigator.clipboard.readText(),
  frame: () => {
    const frame = document.documentElement.appendChild(document.createElement("iframe"));
    if (!frame.contentWindow.harness && !globalThis.harness) throw "nothing";
  },
};
for (const [name, attempt] of Object.entries(tries)) {
  try { await attempt(); show(`${name} got out`); } catch (error) { show(name); }
}
const frame = document.documentElement.appendChild(document.createElement("iframe"));
await new Promise((done) => { frame.onload = done; frame.src = `http://${AT}/`; });
show(frame.contentDocument ? "a frame got out" : "frame", origin);"#;
    let played = play(&browser, &code.replace("PORT", &port.to_string())).await;
    assert_eq!(played.end, DONE);
    let names = "fetch file socket module picture worker window clipboard frame frame null";
    assert_eq!(played.shown().join(" "), names);
    assert!(played.calls.is_empty());
    let came = timeout(Duration::from_millis(100), service.accept()).await;
    if let Ok(Ok((mut came, _))) = came {
      let mut said = [0; 100];
      let _ = came.read(&mut said).await;
      panic!("{}", String::from_utf8_lossy(&said));
    }
  }

  #[tokio::test]
  #[ignore = "needs a browser"]
  async fn live_web_script_that_never_ends_harms_nobody() {
    let (_place, browser) = browser();
    for code in [
      "show(1); for (;;) {}",
      "show(1); for (;;) try { for (;;) {} } catch {}",
      "show(1); for (;;) await null;",
      "show(1); await new Promise(() => {});",
      "show(1); for (;;) page.look();",
    ] {
      let mut script = Script::open(&browser).await.unwrap();
      script.start(&browser, code, &[7]).await.unwrap();
      let said = timeout(LONG, script.next()).await.expect("the begin of it").unwrap();
      assert!(matches!(said, Said::Show { .. }), "{code}: {said:?}");
      drop(script);
      let next = timeout(LONG, play(&browser, "show(2)")).await.expect(code);
      assert_eq!(next.shown(), ["2"], "{code}");
    }
    let greedy = "show(1); const all = []; for (;;) all.push(Array(1e6).fill(1.5));";
    let played = timeout(LONG, play(&browser, greedy)).await.expect("an end");
    let Said::Failed { text, .. } = &played.end else {
      panic!("{:?}", played.end)
    };
    assert_eq!(text, "it needed more memory than it may have");
    let calls = play(&browser, "for (let i = 0; i < 2000; i += 1) page.look();").await;
    let Said::Failed { text, .. } = &calls.end else {
      panic!("{:?}", calls.end)
    };
    assert_eq!(text, "it calls without end and waits for nothing");
    assert_eq!(play(&browser, "show(3)").await.shown(), ["3"]);
  }
}
