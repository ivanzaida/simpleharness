use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};
use tokio::task::spawn_blocking;
use tokio_util::sync::{CancellationToken, DropGuard};
use url::Url;

use super::guard::Guard;
use super::pages::Kept;
use crate::browser::{Browser, Button, Choice, Click, Fault, Held, NewProblem, Picture, Pressed, Source, Tab, Target};
use crate::tools::picture::{self, Album};
use crate::tools::web_fetch::{PART, parts};

const MOST_PAGES: usize = 5;
const OPENING: Duration = Duration::from_secs(30);
const WAITING: Duration = Duration::from_secs(10);
/// The script has no longer than that, so more would say nothing.
const LONGEST: Duration = Duration::from_secs(60);

pub struct Hands<'a> {
  pub browser: Arc<Browser>,
  pub kept: &'a mut Kept,
  pub guard: &'a Guard,
  pub album: Album,
  pub words_for_pictures: BTreeMap<u64, String>,
  closed_at: Vec<Url>,
  told_upto: BTreeMap<u64, u64>,
  stop: CancellationToken,
  _stop: DropGuard,
}

/// What the script left out at the end is `null`.
struct Given {
  name: &'static str,
  example: &'static str,
  values: std::vec::IntoIter<Value>,
}

const EXAMPLES: [(&str, &str); 17] = [
  ("goto", r#"page.goto("http://localhost:3000")"#),
  ("look", "page.look()`, `page.look(12)` or `page.look({ part: 2 })"),
  ("click", r#"page.click(12)` or `page.click("text=Save")"#),
  ("fill", r#"page.fill(14, "Ada")"#),
  ("press", r#"page.press("Enter")` or `page.press(14, "Enter")"#),
  (
    "selectOption",
    r#"page.selectOption(15, "Blue")`, `page.selectOption(15, ["Blue", "Red"])` or `page.selectOption(15, { index: 0 })"#,
  ),
  ("hover", r#"page.hover(12)` or `page.hover("nav a")"#),
  ("setInputFiles", r#"page.setInputFiles(16, "tests/data/ada.csv")"#),
  (
    "waitForSelector",
    r##"page.waitForSelector("#done", { state: "visible" })"##,
  ),
  ("waitForTimeout", "page.waitForTimeout(500)"),
  ("waitForURL", r#"page.waitForURL("**/done", { timeout: 10000 })"#),
  ("setViewportSize", "page.setViewportSize({ width: 390, height: 844 })"),
  (
    "screenshot",
    "page.screenshot()`, `page.screenshot({ fullPage: true })` or `page.screenshot(12)",
  ),
  ("evaluate", "page.evaluate(() => document.title)"),
  ("wheel", "page.mouse.wheel(0, 600)"),
  ("close", "page.close()"),
  ("newPage", "browser.newPage()"),
];

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Limit {
  timeout: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Opening {
  timeout: Option<f64>,
  /// Whoever knows Playwright writes it. It is waited for as long as makes sense in any case.
  #[serde(rename = "waitUntil")]
  _wait_until: Option<IgnoredAny>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Looking {
  part: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Clicking {
  button: Option<Button>,
  click_count: Option<u32>,
  #[serde(default)]
  modifiers: Vec<String>,
  timeout: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Waiting {
  state: Option<State>,
  timeout: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
  Visible,
  Attached,
  Hidden,
  Detached,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Size {
  width: u32,
  height: u32,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Drawing {
  #[serde(default)]
  full_page: bool,
  path: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany<T> {
  Many(Vec<T>),
  One(T),
}

impl<T> OneOrMany<T> {
  fn all(self) -> Vec<T> {
    match self {
      Self::Many(all) => all,
      Self::One(one) => vec![one],
    }
  }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Written {
  Function(String),
  Expression(String),
}

#[derive(Deserialize)]
struct LastSeenAt {
  address: String,
  shown: u64,
  until: f64,
  #[serde(default)]
  fits: bool,
}

impl Given {
  fn new(name: &str, values: Vec<Value>) -> Result<Self, Fault> {
    let known = EXAMPLES.iter().find(|(known, _)| *known == name);
    let (name, example) = known.ok_or_else(|| Fault::new(format!("There is no function `{name}`.")))?;
    Ok(Self {
      name,
      example,
      values: values.into_iter(),
    })
  }

  fn wrong(&self, why: &str) -> Fault {
    Fault::new(format!(
      "`{}` was called with {why}. It is called as `{}`.",
      self.name, self.example
    ))
  }

  fn next(&mut self) -> Option<Value> {
    self.values.next().filter(|value| !value.is_null())
  }

  fn read<T: DeserializeOwned>(&self, value: Value) -> Result<T, Fault> {
    T::deserialize(value).map_err(|error| self.wrong(&format!("a value that does not fit: {error}")))
  }

  fn must<T: DeserializeOwned>(&mut self, what: &str) -> Result<T, Fault> {
    let value = self.next().ok_or_else(|| self.wrong(&format!("no {what}")))?;
    T::deserialize(value).map_err(|_| self.wrong(&format!("something that is no {what}")))
  }

  fn target(&mut self) -> Result<Target, Fault> {
    self.must("number of a control and no selector")
  }

  fn text(&mut self, what: &str) -> Result<String, Fault> {
    match self.next() {
      Some(Value::String(text)) => Ok(text),
      // The number that belongs into a field is given as one.
      Some(Value::Number(number)) => Ok(number.to_string()),
      Some(_) => Err(self.wrong(&format!("something that is no {what}"))),
      None => Err(self.wrong(&format!("no {what}"))),
    }
  }

  fn options<T: DeserializeOwned + Default>(mut self) -> Result<T, Fault> {
    let options = match self.next() {
      Some(options) => self.read(options)?,
      None => T::default(),
    };
    match self.next() {
      Some(_) => Err(self.wrong("too many values")),
      None => Ok(options),
    }
  }

  fn limit(self) -> Result<Option<Duration>, Fault> {
    let Limit { timeout } = self.options()?;
    Ok(milliseconds(timeout))
  }
}

fn milliseconds(given: Option<f64>) -> Option<Duration> {
  let given = given?;
  // In Playwright 0 is no limit at all.
  let given = if given <= 0.0 {
    LONGEST.as_secs_f64()
  } else {
    given / 1000.0
  };
  Some(Duration::from_secs_f64(given.min(LONGEST.as_secs_f64())))
}

fn nothing() -> Value {
  json!({})
}

impl<'a> Hands<'a> {
  pub fn new(browser: Arc<Browser>, kept: &'a mut Kept, guard: &'a Guard) -> Self {
    let stop = CancellationToken::new();
    Self {
      browser,
      kept,
      guard,
      album: Album::default(),
      words_for_pictures: BTreeMap::new(),
      closed_at: Vec::new(),
      told_upto: BTreeMap::new(),
      _stop: stop.clone().drop_guard(),
      stop,
    }
  }

  pub fn new_problems(&mut self) -> Vec<NewProblem> {
    let mut new = Vec::new();
    for tab in &self.kept.tabs {
      let told = self.told_upto.entry(tab.id).or_default();
      let its = tab.problems(*told);
      *told = its.last().map_or(*told, |last| last.number);
      new.extend(its);
    }
    new
  }

  pub fn heard(&self, page: u64, upto: u64) {
    if let Some(tab) = self.kept.tabs.iter().find(|tab| tab.id == page) {
      tab.heard(upto);
    }
  }

  /// What was shown can also come from a page that is closed by now.
  pub fn sites(&self) -> Vec<Url> {
    let open = self.kept.tabs.iter().filter_map(Tab::site);
    self.closed_at.iter().cloned().chain(open).collect()
  }

  pub async fn rest(&mut self) -> Result<(), Fault> {
    for tab in &mut self.kept.tabs {
      tab.rest(self.guard).await?;
    }
    Ok(())
  }

  pub async fn call(&mut self, page: Option<u64>, name: &str, values: Vec<Value>) -> Result<Value, Fault> {
    let given = Given::new(name, values)?;
    let Some(page) = page else {
      given.options::<Limit>()?;
      if self.kept.tabs.len() >= MOST_PAGES {
        return Err(Fault::new(format!(
          "There are {MOST_PAGES} pages already, and no more at a time. Close one with `page.close()`; \
           `browser.pages()` has them all."
        )));
      }
      let id = self.kept.next();
      self.kept.tabs.push(Tab::new(self.browser.clone(), id));
      return Ok(json!({"value": id}));
    };
    let at = self.kept.tabs.iter().position(|tab| tab.id == page);
    let at = at.ok_or_else(|| Fault::new("That page is closed. `browser.pages()` has those that are open."))?;
    if name == "close" {
      self.closed_at.extend(self.kept.tabs.remove(at).site());
      return Ok(nothing());
    }
    if name == "screenshot" {
      return self.screenshot(at, given).await;
    }
    use_page(&mut self.kept.tabs[at], self.guard, given).await
  }

  async fn screenshot(&mut self, at: usize, mut given: Given) -> Result<Value, Fault> {
    let place: u64 = given.must("place")?;
    let target = match given.values.as_slice().first() {
      Some(Value::Number(_) | Value::String(_)) => Some(given.target()?),
      _ => None,
    };
    let Drawing { full_page, path } = given.options()?;
    if path.is_some() {
      return Err(Fault::new(
        "The picture goes into the answer, where you see it, and no file is written. Leave out `path`.",
      ));
    }
    let of = match &target {
      Some(target) => Picture::Of(target),
      None if full_page => Picture::Page,
      None => Picture::Window,
    };
    let taken = self.kept.tabs[at].picture(self.guard, of).await?;
    let mut words = match self.album.leaves_out("A screenshot was") {
      Some(words) => words,
      None => {
        let stop = self.stop.clone();
        let seen = spawn_blocking(move || picture::see(&taken.png, &stop)).await;
        let seen = seen.map_err(|_| Fault::new("The screenshot could not be made ready."))?;
        self.album.take("The screenshot", seen)
      }
    };
    if taken.is_cut {
      words += "\n[The page is larger than what is in the picture.]";
    }
    self.words_for_pictures.insert(place, words);
    Ok(nothing())
  }
}

async fn use_page(tab: &mut Tab, guard: &Guard, mut given: Given) -> Result<Value, Fault> {
  match given.name {
    "goto" => {
      let address = given.text("address")?;
      let Opening { timeout, .. } = given.options()?;
      let url = address_of(&address, tab.address().as_deref())?;
      guard.remember_if_named(&url);
      tab.goto(guard, url, milliseconds(timeout).unwrap_or(OPENING)).await?;
    }
    "look" => {
      let target = match given.values.as_slice().first() {
        Some(Value::Number(_) | Value::String(_)) => Some(given.target()?),
        _ => None,
      };
      let Looking { part } = given.options()?;
      let look = tab.look(guard, target.as_ref()).await?;
      return Ok(json!({"value": one_part(&look.text, look.is_cut, part, target.as_ref())?}));
    }
    "click" => {
      let target = given.target()?;
      let Clicking {
        button,
        click_count,
        modifiers,
        timeout,
      } = given.options()?;
      let held: Vec<_> = modifiers.iter().map(String::as_str).collect();
      let click = Click {
        button: button.unwrap_or_default(),
        count: click_count.unwrap_or(1).clamp(1, 3),
        held: Held::read(&held).map_err(Fault::new)?,
      };
      tab.click(guard, &target, &click, milliseconds(timeout)).await?;
    }
    "hover" => {
      let target = given.target()?;
      tab.hover(guard, &target, given.limit()?).await?;
    }
    "fill" => {
      let target = given.target()?;
      let text = given.text("text")?;
      tab.fill(guard, &target, &text, given.limit()?).await?;
    }
    "press" => {
      let target = match given.values.as_slice() {
        [_, Value::String(_), ..] => Some(given.target()?),
        _ => None,
      };
      let keys = given.text("key")?;
      let keys = Pressed::read(&keys).map_err(Fault::new)?;
      tab.press(guard, target.as_ref(), &keys, given.limit()?).await?;
    }
    "selectOption" => {
      let target = given.target()?;
      let choices = match given.next() {
        Some(choices) => given.read::<OneOrMany<Choice>>(choices)?.all(),
        None => Vec::new(),
      };
      tab.choose(guard, &target, &choices, given.limit()?).await?;
    }
    "setInputFiles" => {
      let target = given.target()?;
      let paths: OneOrMany<String> = given.must("path and no array of paths")?;
      let limit = given.limit()?;
      let mut files = Vec::new();
      for path in paths.all() {
        files.push(guard.may_give(&path).await.map_err(Fault::new)?.full);
      }
      tab.give_files(guard, &target, &files, limit).await?;
    }
    "wheel" => {
      let right: f64 = given.must("way to the right in pixels")?;
      let down: f64 = given.must("way down in pixels")?;
      given.options::<Limit>()?;
      tab.wheel(guard, right, down).await?;
    }
    "waitForSelector" => {
      let selector = given.must::<String>("selector")?;
      let Waiting { state, timeout } = given.options()?;
      let is_there = !matches!(state, Some(State::Hidden | State::Detached));
      let limit = milliseconds(timeout).unwrap_or(WAITING);
      tab.wait_for(guard, &selector, is_there, limit).await?;
    }
    "waitForTimeout" => {
      let long: f64 = given.must("time in milliseconds")?;
      given.options::<Limit>()?;
      tab
        .wait(guard, Duration::from_secs_f64((long / 1000.0).clamp(0.0, 3600.0)))
        .await?;
    }
    "waitForURL" => return wait_for_url(tab, guard, given).await,
    "setViewportSize" => {
      let Size { width, height } = given.must("object with `width` and `height`")?;
      given.options::<Limit>()?;
      if !(50..=4_000).contains(&width) || !(50..=4_000).contains(&height) {
        return Err(Fault::new("A window has between 50 and 4000 pixels on each side."));
      }
      tab.set_size(guard, (width, height)).await?;
    }
    "evaluate" => {
      let what = match given.must("function and no text")? {
        Written::Function(function) => Source::Function(function),
        Written::Expression(expression) => Source::Expression(expression),
      };
      let arguments: Vec<_> = given.values.collect();
      return Ok(json!({"value": tab.evaluate(guard, &what, &arguments).await?}));
    }
    other => return Err(Fault::new(format!("There is no function `{other}`."))),
  }
  Ok(nothing())
}

async fn wait_for_url(tab: &mut Tab, guard: &Guard, mut given: Given) -> Result<Value, Fault> {
  use crate::browser::Host;
  let wanted = given.text("address")?;
  let options = given.next();
  let Waiting { timeout, .. } = options.map_or_else(|| Ok(Waiting::default()), |options| given.read(options))?;
  let at: Option<LastSeenAt> = given.next().map(|at| given.read(at)).transpose()?;
  if at.as_ref().is_some_and(|at| at.fits) {
    tab.settle(guard).await?;
    return Ok(nothing());
  }
  let limit = milliseconds(timeout).unwrap_or(WAITING);
  let until = match &at {
    Some(at) => Duration::from_secs_f64(at.until.clamp(0.0, 3600.0)),
    None => guard.clock().now() + limit,
  };
  let at = at.map(|at| (at.address, at.shown));
  let (address, shown) = tab.wait_for_url(guard, &wanted, at, until).await?;
  Ok(json!({"value": {"address": address, "shown": shown, "until": until.as_secs_f64()}}))
}

fn address_of(given: &str, now: Option<&str>) -> Result<Url, Fault> {
  let given = given.trim();
  let whole = "Give the whole address, as in `page.goto(\"http://localhost:3000/\")`.";
  let url = match Url::parse(given) {
    Ok(url) => url,
    Err(url::ParseError::RelativeUrlWithoutBase) => {
      let base = now.and_then(|now| Url::parse(now).ok()).filter(|now| now.has_host());
      let url = base.and_then(|base| base.join(given).ok());
      url.ok_or_else(|| Fault::new(format!("That is only a part of an address. {whole}")))?
    }
    Err(error) => return Err(Fault::new(format!("That is no address ({error}). {whole}"))),
  };
  match url.scheme() {
    "http" | "https" => {}
    "file" => {
      return Err(Fault::new(
        "Files are not opened as pages. To try one out, start a server for its folder with `run_command` and open its \
         address, `http://localhost:...`. To read one, take `read_file`.",
      ));
    }
    // `localhost:3000` is read as an address of the kind `localhost`.
    other if given.starts_with(&format!("{other}:")) && !given.contains("//") && other != "javascript" => {
      return Err(Fault::new(format!(
        "Only addresses that begin with http:// or https:// are opened here. {whole}"
      )));
    }
    _ => {
      return Err(Fault::new(format!(
        "Only addresses that begin with http:// or https:// are opened here. {whole} A script runs in the page with \
         `page.evaluate`."
      )));
    }
  }
  if !url.username().is_empty() || url.password().is_some() {
    return Err(Fault::new(
      "There is a name or a password in the address. Give it without: no sign-in is sent from here.",
    ));
  }
  Ok(url)
}

fn one_part(text: &str, is_cut: bool, part: Option<usize>, target: Option<&Target>) -> Result<String, Fault> {
  let of = match target {
    Some(Target::Number(number)) => format!("{number}, "),
    Some(Target::Selector(selector)) => format!("{}, ", json!(selector)),
    None => String::new(),
  };
  let parts = parts(text);
  let (all, part) = (parts.len(), part.unwrap_or(1));
  let Some(mut shown) = part
    .checked_sub(1)
    .and_then(|part| parts.get(part))
    .map(|part| (*part).to_owned())
  else {
    let parts = if all == 1 { "one part" } else { &format!("{all} parts") };
    return Err(Fault::new(format!(
      "What was to be looked at has only {parts}, counted from 1."
    )));
  };
  if all > 1 {
    let next = match part < all {
      true => format!(" `page.look({of}{{ part: {} }})` has the next one.", part + 1),
      false => String::new(),
    };
    shown += &format!("\n[Part {part} of {all}, each of about {} KB.{next}]", PART / 1024);
  }
  if is_cut && part == all {
    shown += "\n[The page has more than what is read of it.]";
  }
  if shown.is_empty() {
    shown = "[Nothing to see and nothing to press.]".into();
  }
  Ok(shown)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn browser_opens_only_addresses_of_the_web() {
    let address = |given: &str| address_of(given, Some("http://localhost:3000/a/b?c")).map(String::from);
    assert_eq!(address(" http://localhost:3000 ").unwrap(), "http://localhost:3000/");
    assert_eq!(address("/d").unwrap(), "http://localhost:3000/d");
    assert_eq!(address("d#e").unwrap(), "http://localhost:3000/a/d#e");
    for (given, said) in [
      ("file:///C:/a.html", "start a server for its folder"),
      ("C:\\a.html", "begin with http://"),
      ("localhost:3000", "begin with http://"),
      ("about:blank", "begin with http://"),
      ("javascript:alert(1)", "`page.evaluate`"),
      ("data:text/html,<p>", "begin with http://"),
      ("http://ada:secret@localhost", "no sign-in is sent"),
      ("http://", "That is no address"),
    ] {
      let fault = address(given).unwrap_err();
      assert!(fault.ours.contains(said), "{given}: {}", fault.ours);
    }
    let part = address_of("/d", None).unwrap_err();
    assert!(
      part.ours.starts_with("That is only a part of an address."),
      "{}",
      part.ours
    );
  }

  #[test]
  fn browser_says_how_a_function_is_called() {
    let given = |name: &str, values: Value| Given::new(name, values.as_array().unwrap().clone()).unwrap();
    let fault = given("fill", json!([null, "Ada"])).target().unwrap_err();
    assert_eq!(
      fault.ours,
      "`fill` was called with no number of a control and no selector. It is called as `page.fill(14, \"Ada\")`."
    );
    let mut click = given("click", json!([12, {"force": true}]));
    assert_eq!(click.target(), Ok(Target::Number(12)));
    let fault = click.options::<Clicking>().err().unwrap();
    assert!(
      fault.ours.contains("unknown field `force`, expected one of `button`"),
      "{}",
      fault.ours
    );
    let fault = given("hover", json!([{}, 1, 2])).options::<Limit>().err().unwrap();
    assert!(fault.ours.contains("too many values"), "{}", fault.ours);
    assert_eq!(milliseconds(Some(0.0)), Some(LONGEST));
    assert_eq!(milliseconds(Some(1500.0)), Some(Duration::from_millis(1500)));
  }

  #[test]
  fn browser_shows_a_long_page_in_parts() {
    let long = "A line of a page.\n".repeat(4_000);
    let first = one_part(&long, true, None, None).unwrap();
    assert!(first.ends_with("[Part 1 of 2, each of about 36 KB. `page.look({ part: 2 })` has the next one.]"));
    let last = one_part(&long, true, Some(2), Some(&Target::Selector("#a".into()))).unwrap();
    assert!(last.ends_with("[Part 2 of 2, each of about 36 KB.]\n[The page has more than what is read of it.]"));
    for wrong in [0, 3] {
      let fault = one_part(&long, false, Some(wrong), None).unwrap_err();
      assert!(fault.ours.contains("only 2 parts"), "{}", fault.ours);
    }
    assert_eq!(
      one_part("", false, None, None).unwrap(),
      "[Nothing to see and nothing to press.]"
    );
  }
}
