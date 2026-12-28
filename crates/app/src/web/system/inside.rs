use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq_browser::agent::{AgentOptions, Desk, Tool};
use lurq_browser::{Settle, Watch, WebPage};
use serde::Deserialize;
use serde_json::{Value, json};
use simpleharness_link::pages::{INSIDE, On, Shot};
use simpleharness_link::turn::Image;
use tokio::runtime::Handle;
use tokio::time::timeout;

use crate::known::lock;
use crate::web::agent::hands::Hands;
use crate::web::agent::words;
use crate::web::{Act, Aim, NotDone, Read, Reading, Spot, What};

const SECRETS: &str = include_str!("scripts/secrets.js");
const BESIDE: &str = include_str!("scripts/beside.js");
/// The page's own scripts do not see it.
const WORLD: &str = "simpleharness";
const HEARS: &str = "simpleharnessHears";
/// A page that a script holds says nothing at all.
const SILENCE: Duration = Duration::from_secs(12);
const HIGHEST: f64 = 8_000.0;
const WIDEST: f64 = 4_000.0;
const MOST_NAMES: usize = 20_000;

/// All that presses goes through the desk of lurq_browser, which knows as well when the person is in the page, also by what no
/// window hears of, such as an input method.
#[derive(Clone)]
pub struct Inside(Arc<Inner>);

struct Inner {
  page: WebPage,
  desk: Desk,
  hands: Arc<Hands>,
  runtime: Handle,
  /// No element ever gets the number of another, also not in the next document.
  next: AtomicU64,
  names: Mutex<HashMap<u64, (String, String)>>,
  watch: Mutex<Option<Watch>>,
}

#[derive(Deserialize)]
struct Fault {
  ours: String,
  #[serde(default)]
  theirs: String,
  #[serde(default)]
  again: bool,
}

impl From<Fault> for NotDone {
  fn from(Fault { ours, theirs, again }: Fault) -> Self {
    let why = format!("{ours}\n{theirs}").trim_end().to_owned();
    match again {
      true => Self::NotYet(why),
      false => Self::Never(why),
    }
  }
}

fn between_two_documents() -> NotDone {
  NotDone::NotYet(words::ON_ITS_WAY.into())
}

impl Inside {
  pub fn new(page: &WebPage, hands: &Arc<Hands>, runtime: Handle) -> Self {
    let gate = hands.clone();
    let desk = Desk::new(AgentOptions {
      tools: vec![Tool::Click, Tool::Type, Tool::Key, Tool::Cdp],
      on_use: Arc::new(move |wanted| {
        if gate.is_acting() {
          wanted.reply.allow();
        }
      }),
      // Each act is only a part of ours, and we wait at the end of it.
      settle: Settle {
        quiet: Duration::ZERO,
        limit: SILENCE,
      },
      // Whoever waits for the person looks at the page anew afterwards.
      patience: Duration::ZERO,
      ..AgentOptions::default()
    });
    desk.put(page);
    let own = Self(Arc::new(Inner {
      page: page.clone(),
      desk,
      hands: hands.clone(),
      runtime,
      next: AtomicU64::new(1),
      names: Mutex::default(),
      watch: Mutex::default(),
    }));
    listens(page, hands);
    own.watches_from_the_start();
    own
  }

  pub fn watches_from_the_start(&self) {
    let script = json!({"source": SECRETS, "worldName": WORLD, "runImmediately": true});
    drop(self.0.page.cdp("Page.addScriptToEvaluateOnNewDocument", script));
  }

  async fn cdp(&self, method: &str, params: Value) -> Result<Value, NotDone> {
    match timeout(SILENCE, self.0.page.cdp(method, params)).await {
      Err(_) => Err(NotDone::Never(words::NO_ANSWER.into())),
      Ok(Err(_)) => Err(between_two_documents()),
      Ok(Ok(said)) => Ok(said),
    }
  }

  /// An act of the desk is done to its end, also if nobody waits for it any more: a button that was pressed is let go of. Only
  /// after [`NotDone::ByPerson`] nothing of it was done, so after all else it is not tried again.
  async fn by_the_desk(&self, tool: Tool, args: Value) -> Result<Value, NotDone> {
    let (desk, name) = (self.0.desk.clone(), format!("page_{}", tool.name()));
    let done = self.0.runtime.spawn(async move { desk.call(&name, args).await });
    match done.await {
      Ok(Ok(lurq_browser::agent::Answer::Json(mut said))) => Ok(said["value"].take()),
      Ok(Ok(_)) => Ok(Value::Null),
      Ok(Err(why)) if why.starts_with("a person is working") || why.contains("did not allow") => Err(NotDone::ByPerson),
      Ok(Err(why)) if why.contains("does not answer") => Err(NotDone::Never(words::NO_ANSWER.into())),
      _ => Err(NotDone::Never(words::BROKE_OFF.into())),
    }
  }

  async fn world(&self) -> Result<Value, NotDone> {
    let mut tree = self.cdp("Page.getFrameTree", json!({})).await?;
    let world = json!({"frameId": tree["frameTree"]["frame"]["id"].take(), "worldName": WORLD});
    let mut world = self.cdp("Page.createIsolatedWorld", world).await?;
    Ok(world["executionContextId"].take())
  }

  fn script(&self, call: &str) -> String {
    let next = self.0.next.load(Ordering::Relaxed);
    let typed = json!(self.0.hands.secrets.by_telling_beginning());
    format!(
      "(globalThis.harness ??= {INSIDE}({BESIDE})).begin({next}, {typed});\
       Promise.resolve(globalThis.harness.{call}).then((said) => ({{said, now: globalThis.harness.now()}}))"
    )
  }

  async fn evaluation(&self, call: &str) -> Result<Value, NotDone> {
    Ok(json!({
      "expression": self.script(call),
      "contextId": self.world().await?,
      "returnByValue": true,
      "awaitPromise": true,
    }))
  }

  async fn run(&self, call: &str) -> Result<Said, NotDone> {
    let evaluation = self.evaluation(call).await?;
    self.understands(self.cdp("Runtime.evaluate", evaluation).await?)
  }

  async fn run_unless_the_person_is_there(&self, call: &str) -> Result<Said, NotDone> {
    let evaluation = self.evaluation(call).await?;
    let args = json!({"method": "Runtime.evaluate", "params": evaluation});
    let ran = self.by_the_desk(Tool::Cdp, args).await?;
    self.understands(ran)
  }

  fn understands(&self, mut ran: Value) -> Result<Said, NotDone> {
    if ran.get("exceptionDetails").is_some() {
      // Not a word of it: it can hold what stands in the page.

      tracing::warn!("a script of ours failed in a page");
      return Err(NotDone::Never(words::NOT_UNDERSTOOD.into()));
    }
    #[derive(Deserialize)]
    struct Now {
      title: String,
      address: String,
    }
    let (now, said) = (
      ran["result"]["value"]["now"].take(),
      ran["result"]["value"]["said"].take(),
    );
    let Ok(now) = Now::deserialize(now) else {
      return Err(between_two_documents());
    };
    if let Some(next) = said["next"].as_u64() {
      self.0.next.fetch_max(next, Ordering::Relaxed);
    }
    if let Some(Ok(fault)) = said.get("fault").map(Fault::deserialize) {
      return Err(fault.into());
    }
    Ok(Said {
      what: said,
      address: now.address,
      title: now.title,
    })
  }

  fn meant(&self, on: &On) -> String {
    match on {
      On::Number(number) => {
        let was = lock(&self.0.names).get(number).cloned();
        let was = was.map(|(kind, name)| json!({"kind": kind, "name": name}));
        format!("{number}, {}", was.unwrap_or_default())
      }
      On::Text(words) => format!("{}, null", json!(format!("text={words}"))),
    }
  }

  pub async fn finds(self, aim: Aim) -> Result<Spot, NotDone> {
    let (call, is_field) = match &aim {
      Aim::Press(on) => (format!("ready({}, true)", self.meant(on)), false),
      Aim::Field(on) => (format!("field({}, null)", self.meant_alone(on)), true),
      Aim::Focus(on) | Aim::List(on) => (format!("ready({}, false)", self.meant(on)), false),
      Aim::Middle => ("middle()".into(), false),
    };
    let found = self.run(&call).await?.what;
    let side = |name: &str| found[name].as_f64().unwrap_or_default() as f32;
    let way = found["way"].as_str();
    Ok(Spot {
      number: found["number"].as_u64().unwrap_or_default(),
      at: (side("x"), side("y")),
      is_pressed_before: is_field && matches!(way, Some("text" | "lines")),
    })
  }

  pub fn begins(&self) {
    let watch = self.0.page.watch();
    *lock(&self.0.watch) = Some(watch);
  }

  pub async fn does(self, act: Act) -> Result<(), NotDone> {
    self.begins();
    match act {
      Act::Press { spot, twice } => self.presses(spot, twice).await,
      Act::Write { number, text } => self.writes(number, &text).await,
      Act::Key { on, keys } => {
        if is_of_the_clipboard(&keys) {
          return Err(NotDone::Never(words::CLIPBOARD.into()));
        }
        if let Some(number) = on {
          self
            .run_unless_the_person_is_there(&format!("focus({number}, null)"))
            .await?;
        }
        self.key(&keys).await
      }
      Act::Choose { number, choice } => {
        let choose = format!("chooses({number}, {})", json!(choice));
        self.run_unless_the_person_is_there(&choose).await.map(drop)
      }
      Act::Scroll {
        spot: Spot { at: (x, y), .. },
        right,
        down,
      } => {
        let turn = json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": right, "deltaY": down});
        let args = json!({"method": "Input.dispatchMouseEvent", "params": turn});
        self.by_the_desk(Tool::Cdp, args).await.map(drop)
      }
    }
  }

  async fn key(&self, keys: &str) -> Result<(), NotDone> {
    let keys = keys.replace("ControlOrMeta", "Control");
    self.by_the_desk(Tool::Key, json!({"key": keys})).await.map(drop)
  }

  /// To its end, also if nobody waits for it any more: a page that is still armed keeps the next press of the person from
  /// whatever they press.
  async fn presses(&self, spot: Spot, twice: bool) -> Result<(), NotDone> {
    let own = self.clone();
    let pressed = self
      .0
      .runtime
      .spawn(async move { own.arms_and_presses(spot, twice).await });
    let broke_off = |_| Err(NotDone::Never(words::BROKE_OFF.into()));
    pressed.await.unwrap_or_else(broke_off)
  }

  async fn arms_and_presses(&self, spot: Spot, twice: bool) -> Result<(), NotDone> {
    let Spot { number, at: (x, y), .. } = spot;
    self.run(&format!("arm({number}, {x}, {y})")).await?;
    let pressed = self
      .by_the_desk(Tool::Click, json!({"x": x, "y": y, "double": twice}))
      .await;
    let let_go = self.run("disarm()").await;
    let is_left = |said: &Result<Said, NotDone>| said.as_ref().err() == Some(&between_two_documents());
    match pressed {
      Err(why) if why == NotDone::ByPerson || !is_left(&let_go) => return Err(why),
      _ => {}
    }
    match let_go {
      Ok(said) if said.what["isIntoFrame"] == true => self.0.hands.complains(words::INTO_A_FRAME),
      Ok(_) => {}
      // Without an answer the page is being left, and that is what the press has set off.
      Err(why) if why == between_two_documents() => {}
      Err(why) => return Err(why),
    }
    Ok(())
  }

  async fn writes(&self, number: u64, text: &str) -> Result<(), NotDone> {
    let field = self.run(&format!("field({number}, null)")).await?;
    let written = json!(text);
    match field.what["way"].as_str() {
      Some("date" | "slider") => {
        self
          .run_unless_the_person_is_there(&format!("puts({number}, {written})"))
          .await?;
      }
      Some("text") if text.contains(['\n', '\r']) => {
        return Err(NotDone::Never(words::ONE_LINE.into()));
      }
      _ => {
        self.run(&format!("gives({number}, {written})")).await?;
        self
          .run_unless_the_person_is_there(&format!("selectAll({number})"))
          .await?;
        match text {
          "" => self.key("Delete").await?,
          text => {
            let args = json!({"text": text.replace("\r\n", "\n")});
            self.by_the_desk(Tool::Type, args).await?;
          }
        }
      }
    }
    let shows = self.run(&format!("showsInstead({number}, {written})")).await;
    if let Ok(Said { what, .. }) = shows
      && what.is_object()
    {
      let complaint = words::made_something_else(number, what["value"].as_str());
      self.0.hands.complains(&complaint);
    }
    Ok(())
  }

  pub async fn reads(self, what: Reading) -> Result<Read, NotDone> {
    match what {
      Reading::WhereItIs => Ok(self.run("now()").await?.read(|_| What::Nothing)),
      Reading::Look(of) => {
        let (looked, text) = self.looks(of).await?;
        Ok(looked.read(|_| What::Text(text)))
      }
      Reading::Is { text, there } => {
        let selector = json!(format!("text={text}"));
        let (said, is_there) = match self.run(&format!("there({selector}, true, 0)")).await {
          Ok(said) => (said, true),
          Err(NotDone::NotYet(_)) => (self.run("now()").await?, false),
          Err(why) => return Err(why),
        };
        Ok(said.read(|_| What::Is(is_there == there)))
      }
      Reading::Picture(shot) => self.picture(shot).await,
    }
  }

  async fn looks(&self, of: Option<On>) -> Result<(Said, String), NotDone> {
    let of = of.map_or("null, null".into(), |on| self.meant(&on));
    let mut looked = self.run(&format!("look({of})")).await?;
    let mut names = lock(&self.0.names);
    if names.len() > MOST_NAMES {
      names.clear();
    }
    let new = Vec::<(u64, String, String)>::deserialize(looked.what["names"].take()).unwrap_or_default();
    names.extend(new.into_iter().map(|(number, kind, name)| (number, (kind, name))));
    drop(names);
    let text = looked.what["text"].as_str().unwrap_or_default().to_owned();
    Ok((looked, text))
  }

  async fn may_be_shown(&self, is_whole: bool) -> Result<Said, NotDone> {
    let values = json!(self.0.hands.secrets.in_texts());
    let said = self.run(&format!("wouldShow({values}, {is_whole})")).await?;
    match said.what == false {
      true => Ok(said),
      false => Err(NotDone::Never(words::NO_PICTURE.into())),
    }
  }

  async fn picture(&self, shot: Shot) -> Result<Read, NotDone> {
    let is_whole = shot != Shot::InSight;
    let part = match &shot {
      Shot::InSight => None,
      Shot::Whole => Some(self.run("size()").await?.what),
      Shot::Only(on) => Some(self.run(&format!("placeOnPage({})", self.meant(on))).await?.what),
    };
    let before = self.may_be_shown(is_whole).await?;
    let ratio = self.run("ratio()").await?.what.as_f64().filter(|ratio| *ratio > 0.0);
    let metrics = self.cdp("Page.getLayoutMetrics", json!({})).await?;
    let seen = &metrics["cssVisualViewport"];
    let of = |value: &Value, name: &str| value[name].as_f64().unwrap_or_default();
    let (x, y, width, height) = match &part {
      Some(part) => (of(part, "x"), of(part, "y"), of(part, "width"), of(part, "height")),
      None => (
        of(seen, "pageX"),
        of(seen, "pageY"),
        of(seen, "clientWidth"),
        of(seen, "clientHeight"),
      ),
    };
    let clip = json!({
      "x": x, "y": y, "width": width.clamp(1.0, WIDEST), "height": height.clamp(1.0, HIGHEST),
      "scale": 1.0 / ratio.unwrap_or(1.0),
    });
    let take = json!({"format": "png", "clip": clip, "captureBeyondViewport": is_whole});
    let mut taken = self.cdp("Page.captureScreenshot", take).await?;
    // The page can have shown it since, or be another one by now.
    let after = self.may_be_shown(is_whole).await?;
    if after.address != before.address {
      return Err(between_two_documents());
    }
    let picture = json!({"media_type": "image/png", "bytes": taken["data"].take()});
    let picture = Image::deserialize(picture).map_err(|_| NotDone::Never(words::NOT_UNDERSTOOD.into()))?;
    let is_cut = height > HIGHEST || width > WIDEST;
    Ok(after.read(|_| What::Picture { picture, is_cut }))
  }

  pub async fn looks_for_use_by_keys(self) -> Result<bool, NotDone> {
    Ok(self.run("isUsedByKeys()").await?.what == true)
  }

  pub async fn remembers_the_focus(self) -> Result<(), NotDone> {
    self.run("remembersTheFocus()").await.map(drop)
  }

  pub async fn leads_the_focus_back(self) {
    // Of another page there is nothing to lead back to.
    let _ = self.run("leadsTheFocusBack()").await;
  }

  pub async fn comes_to_rest(self) -> Result<(), NotDone> {
    let watch = lock(&self.0.watch).take();
    let watch = watch.unwrap_or_else(|| self.0.page.watch());
    let settled = watch.settled(Settle::default()).await;
    settled.map(drop).map_err(|_| NotDone::Never(words::BROKE.into()))
  }

  fn meant_alone(&self, on: &On) -> String {
    match on {
      On::Number(number) => number.to_string(),
      On::Text(words) => json!(format!("text={words}")).to_string(),
    }
  }
}

struct Said {
  what: Value,
  address: String,
  title: String,
}

impl Said {
  fn read(self, what: impl FnOnce(Value) -> What) -> Read {
    Read {
      address: self.address,
      title: self.title,
      what: what(self.what),
    }
  }
}

/// Each document has a world of ours of its own, and only what is asked for there tells us what is typed.
fn listens(page: &WebPage, hands: &Arc<Hands>) {
  page.on_cdp("Runtime.bindingCalled", {
    let hands = hands.clone();
    move |said| {
      #[derive(Deserialize)]
      #[serde(rename_all = "snake_case")]
      enum Heard {
        Holds { field: String, value: String },
        Touched { surely: bool },
      }
      let heard = said["payload"].as_str().filter(|_| said["name"] == HEARS);
      match heard.map(serde_json::from_str) {
        Some(Ok(Heard::Holds { field, value })) => hands.secrets.holds(&field, &value),
        // What comes by an input method and what is dragged the window hands over without a word. No agent writes in the first way.
        Some(Ok(Heard::Touched { surely: true })) => hands.is_pressed_or_written_in(),
        Some(Ok(Heard::Touched { surely: false })) if !hands.is_acting() => hands.is_touched(),
        _ => {}
      }
    }
  });
}

pub fn hears_what_is_typed(page: &WebPage, frame: &str, nothing_watches: impl FnOnce() + Send + 'static) {
  let (of, world) = (page.clone(), json!({"frameId": frame, "worldName": WORLD}));
  page.cdp("Page.createIsolatedWorld", world).then(move |made| {
    let Ok(mut made) = made else { return };
    let context = made["executionContextId"].take();
    drop(of.cdp(
      "Runtime.addBinding",
      json!({"name": HEARS, "executionContextId": context}),
    ));
    let again = json!({
      "expression": "globalThis.secrets?.tellsAgain(), !globalThis.secrets",
      "contextId": context,
      "returnByValue": true,
    });
    of.cdp("Runtime.evaluate", again).then(move |said| {
      if said.is_ok_and(|said| said["result"]["value"] == true) {
        nothing_watches();
      }
    });
  });
}

fn is_of_the_clipboard(keys: &str) -> bool {
  let parts: Vec<String> = keys.split('+').map(str::to_ascii_lowercase).collect();
  let Some((key, held)) = parts.split_last() else {
    return false;
  };
  let holds = |name: &str| held.iter().any(|held| held == name);
  let is_control = ["control", "controlormeta", "meta"].into_iter().any(holds);
  (is_control && matches!(key.as_str(), "c" | "v" | "x" | "insert"))
    || (holds("shift") && matches!(key.as_str(), "insert" | "delete"))
}
