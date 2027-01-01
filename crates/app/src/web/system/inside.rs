#[cfg_attr(windows, path = "inside/windows.rs")]
#[cfg_attr(target_os = "macos", path = "inside/mac.rs")]
mod own;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq_browser::agent::{AgentOptions, Answer, Desk, Tool, Why};
use lurq_browser::{Settle, Watch, WebPage};
use serde::Deserialize;
use serde_json::{Value, json};
use simpleharness_link::pages::{INSIDE, On, Shot};
use tokio::runtime::Handle;

pub use self::own::follows_documents;
use self::own::{CONTROL_OR_META, Eye, TOOLS, listens};
use super::engine::Arrivals;
use crate::known::lock;
use crate::web::agent::hands::Hands;
use crate::web::agent::trace::site_of;
use crate::web::agent::words;
use crate::web::{Act, Aim, NotDone, Read, Reading, Spot, What};

const SECRETS: &str = include_str!("scripts/secrets.js");
const BESIDE: &str = include_str!("scripts/beside.js");
/// The page's own scripts do not see it. Each document has one of its own, and tells us from there what is typed.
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
  eye: Eye,
  desk: Desk,
  hands: Arc<Hands>,
  runtime: Handle,
  /// No element ever gets the number of another, also not in the next document.
  next: AtomicU64,
  names: Mutex<HashMap<u64, Named>>,
  watch: Mutex<Option<Watch>>,
  falls: AtomicU64,
}

#[derive(Clone)]
struct Named {
  kind: String,
  name: String,
  /// The page can have been at one where no agent may be, and the script says the name at no other.
  site: String,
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

/// Not a word of why: it can hold what stands in the page.
fn failed_in_the_page() -> NotDone {
  tracing::warn!("a script of ours failed in a page");
  NotDone::Never(words::NOT_UNDERSTOOD.into())
}

fn between_two_documents() -> NotDone {
  NotDone::NotYet(words::ON_ITS_WAY.into())
}

impl Inside {
  pub fn new(page: &WebPage, hands: &Arc<Hands>, arrivals: &Arrivals, runtime: Handle) -> Self {
    let gate = hands.clone();
    let desk = Desk::new(AgentOptions {
      tools: TOOLS.to_vec(),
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
      eye: Eye::of(page, arrivals),
      desk,
      hands: hands.clone(),
      runtime,
      next: AtomicU64::new(1),
      names: Mutex::default(),
      watch: Mutex::default(),
      falls: AtomicU64::new(0),
    }));
    listens(page, hands);
    own.watches_from_the_start();
    own
  }

  /// An act of the desk is done to its end, also if nobody waits for it any more: a button that was pressed is let go of. Only
  /// after [`NotDone::ByPerson`] nothing of it was done, so after all else it is not tried again.
  async fn by_the_desk(&self, tool: Tool, args: Value) -> Result<Value, NotDone> {
    let (desk, name) = (self.0.desk.clone(), format!("page_{}", tool.name()));
    let falls = || self.0.falls.load(Ordering::Relaxed);
    let before = falls();
    let done = self.0.runtime.spawn(async move { desk.run(&name, args).await });
    match done.await {
      Ok(Ok(Answer::Json(mut said))) => Ok(said["value"].take()),
      Ok(Ok(_)) => Ok(Value::Null),
      Ok(Err(failure)) if matches!(failure.why, Why::ByPerson | Why::NotAllowed) => Err(NotDone::ByPerson),
      // Nor does one that crashed answer, but no script of it is to blame.
      Ok(Err(failure)) if failure.why == Why::NoAnswer && falls() == before => {
        Err(NotDone::Never(words::NO_ANSWER.into()))
      }
      _ => Err(NotDone::Never(words::BROKE_OFF.into())),
    }
  }

  pub fn has_fallen(&self) {
    self.0.falls.fetch_add(1, Ordering::Relaxed);
  }

  fn script(&self, call: &str) -> String {
    let next = self.0.next.load(Ordering::Relaxed);
    let typed = json!(self.0.hands.secrets.by_telling_beginning());
    format!(
      "((globalThis.harness ??= {INSIDE}({BESIDE})).begin({next}, {typed}),\
       Promise.resolve(globalThis.harness.{call}).then((said) => ({{said, now: globalThis.harness.now()}})))"
    )
  }

  async fn run(&self, call: &str) -> Result<Said, NotDone> {
    self.understands(self.evaluates(call).await?)
  }

  async fn run_unless_the_person_is_there(&self, call: &str) -> Result<Said, NotDone> {
    self.understands(self.evaluates_unless_the_person_is_there(call).await?)
  }

  fn understands(&self, mut ran: Value) -> Result<Said, NotDone> {
    #[derive(Deserialize)]
    struct Now {
      title: String,
      address: String,
    }
    let (now, mut said) = (ran["now"].take(), ran["said"].take());
    let Ok(now) = Now::deserialize(now) else {
      return Err(between_two_documents());
    };
    if let Some(next) = said["next"].as_u64() {
      self.0.next.fetch_max(next, Ordering::Relaxed);
    }
    if let Some(Ok(new)) = said.get_mut("names").map(|names| Vec::deserialize(names.take())) {
      let mut names = lock(&self.0.names);
      if names.len() > MOST_NAMES {
        names.clear();
      }
      let site = site_of(&now.address).unwrap_or_default();
      let named = |(number, kind, name): (u64, String, String)| {
        let site = site.clone();
        (number, Named { kind, name, site })
      };
      names.extend(new.into_iter().map(named));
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
        let was = was.map(|Named { kind, name, site }| json!({"kind": kind, "name": name, "site": site}));
        format!("{number}, {}", was.unwrap_or_default())
      }
      On::Text(words) => format!("{}, null", json!(format!("text={words}"))),
    }
  }

  pub async fn finds(self, aim: Aim) -> Result<Spot, NotDone> {
    let (call, is_field) = match &aim {
      Aim::Press(on) => (format!("ready({}, true)", self.meant(on)), false),
      Aim::Field(on) => (format!("field({})", self.meant(on)), true),
      Aim::Focus(on) => (format!("ready({}, false)", self.meant(on)), false),
      Aim::List(on) => (format!("list({})", self.meant(on)), false),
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
            .run_unless_the_person_is_there(&format!("focus({})", self.meant(&On::Number(number))))
            .await?;
        }
        self.key(&keys).await
      }
      Act::Choose { number, choice } => {
        let choose = format!("chooses({number}, {})", json!(choice));
        self.run_unless_the_person_is_there(&choose).await.map(drop)
      }
      Act::Scroll { spot, right, down } => self.scrolls(spot, (right, down)).await,
      Act::Leave(_) => Err(NotDone::Never(words::NOT_KNOWN.into())),
    }
  }

  async fn key(&self, keys: &str) -> Result<(), NotDone> {
    let keys = keys.replace("ControlOrMeta", CONTROL_OR_META);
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
    let field = self.run(&format!("field({})", self.meant(&On::Number(number)))).await?;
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
    let looked = self.run(&format!("look({of})")).await?;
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
    // A page that nobody sees draws nothing, and a picture of it would never come.
    let _awake = self.0.page.stay_awake();
    let is_whole = shot != Shot::InSight;
    let part = match &shot {
      Shot::InSight => None,
      Shot::Whole => Some(self.run("size()").await?.what),
      Shot::Only(on) => Some(self.run(&format!("placeOnPage({})", self.meant(on))).await?.what),
    };
    let before = self.may_be_shown(is_whole).await?;
    let ratio = self.run("ratio()").await?.what.as_f64().filter(|ratio| *ratio > 0.0);
    let taken = self.takes(part.as_ref(), ratio.unwrap_or(1.0)).await;
    let (picture, is_cut) = match taken {
      Err(why) if why == NotDone::Never(words::NO_ANSWER.into()) => {
        self.run("now()").await?;
        return Err(NotDone::Never(words::NOT_DRAWN.into()));
      }
      taken => taken?,
    };
    // The page can have shown it since, or be another one by now.
    let after = self.may_be_shown(is_whole).await?;
    if after.address != before.address {
      return Err(between_two_documents());
    }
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

/// What the script of ours in each document tells of what is typed there.
fn is_told(hands: &Hands, said: &str) {
  #[derive(Deserialize)]
  #[serde(rename_all = "snake_case")]
  enum Heard {
    Holds { field: String, value: String },
    Composes,
  }
  match serde_json::from_str(said) {
    Ok(Heard::Holds { field, value }) => hands.secrets.holds(&field, &value),
    // Of what comes by an input method the window hears no key, and no agent writes in this way.
    Ok(Heard::Composes) => hands.is_pressed_or_written_in(),
    Err(_) => {}
  }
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
