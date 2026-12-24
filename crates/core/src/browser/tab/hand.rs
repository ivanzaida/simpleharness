use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};
use tokio::time::timeout;

use super::super::context::text;
use super::super::devtools::CallError;
use super::keys::{Held, Key, Pressed};
use super::{ANSWERING, Fault, Host, Tab, Target, busy};

const ACTING: Duration = Duration::from_secs(5);
/// What is longer is put in at once, as if it had been pasted.
const MOST_TYPED: usize = 1_000;

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
  #[default]
  Left,
  Right,
  Middle,
}

impl Button {
  /// With the bit that says in an event that it is held.
  fn written(self) -> (&'static str, u32) {
    match self {
      Self::Left => ("left", 1),
      Self::Right => ("right", 2),
      Self::Middle => ("middle", 4),
    }
  }
}

pub struct Click {
  pub button: Button,
  pub count: u32,
  pub held: Held,
}

impl Default for Click {
  fn default() -> Self {
    Self {
      button: Button::Left,
      count: 1,
      held: Held::default(),
    }
  }
}

/// As `page.selectOption` takes it: a value or what stands there, or one of these alone.
#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum Choice {
  Any(String),
  One(ChoiceBy),
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChoiceBy {
  #[serde(skip_serializing_if = "Option::is_none")]
  value: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  label: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  index: Option<usize>,
}

pub enum Source {
  Function(String),
  Expression(String),
}

pub enum Picture<'a> {
  Window,
  Page,
  Of(&'a Target),
}

pub struct Taken {
  pub png: Vec<u8>,
  pub is_cut: bool,
}

#[derive(Deserialize)]
struct Ready {
  x: f64,
  y: f64,
  number: u64,
  way: Option<Way>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Way {
  Text,
  Lines,
  Date,
  Slider,
}

#[derive(Deserialize)]
struct Came {
  came: bool,
  fault: Option<Fault>,
}

impl Tab {
  pub(super) fn until(host: &dyn Host, limit: Option<Duration>) -> Duration {
    host.clock().now() + limit.unwrap_or(ACTING)
  }

  pub(super) async fn input(&self, method: &'static str, params: Value) -> Result<(), Fault> {
    match self.answered(self.view()?.call(method, params)).await? {
      Some(Ok(_)) => Ok(()),
      // Gone in the middle of it, for the page has gone elsewhere.
      Some(Err(CallError::Refused { .. })) | None => self.view().map(drop),
      Some(Err(error)) => Err(error.into()),
    }
  }

  async fn keys(&self, events: impl IntoIterator<Item = Value>) -> Result<(), Fault> {
    for event in events {
      self.input("Input.dispatchKeyEvent", event).await?;
    }
    Ok(())
  }

  async fn mouse(&mut self, kind: &str, (x, y): (f64, f64), more: Value) -> Result<(), Fault> {
    let mut event = json!({"type": kind, "x": x, "y": y, "button": "none"});
    if let (Some(event), Value::Object(more)) = (event.as_object_mut(), more) {
      event.extend(more);
    }
    self.mouse = Some((x, y));
    self.input("Input.dispatchMouseEvent", event).await
  }

  pub async fn click(
    &mut self,
    host: &dyn Host,
    target: &Target,
    click: &Click,
    limit: Option<Duration>,
  ) -> Result<(), Fault> {
    let ready = format!("ready({}, true)", self.meant(target));
    self.press_on(host, &ready, click, Self::until(host, limit)).await?;
    self.settle(host).await
  }

  /// Presses what `ready` finds, and again if the page has put something else there in the last moment.
  async fn press_on(&mut self, host: &dyn Host, ready: &str, click: &Click, until: Duration) -> Result<Ready, Fault> {
    self.is_a_page()?;
    loop {
      let found: Ready = self.patiently(host, until, ready).await?;
      let place = (found.x, found.y);
      let held = click.held.bits();
      self.keys(click.held.down()).await?;
      self.mouse("mouseMoved", place, json!({"modifiers": held})).await?;
      let armed = match self.inside(&format!("arm({})", found.number)).await {
        Err(fault) if fault.again => false,
        armed => armed?,
      };
      let mut came = Came {
        came: false,
        fault: None,
      };
      if armed {
        let (button, bit) = click.button.written();
        for count in 1..=click.count {
          let press = json!({"button": button, "buttons": bit, "clickCount": count, "modifiers": held});
          self.mouse("mousePressed", place, press).await?;
          let release = json!({"button": button, "buttons": 0, "clickCount": count, "modifiers": held});
          self.mouse("mouseReleased", place, release).await?;
        }
        came = match self.ran("disarm()").await? {
          Some(said) => Came::deserialize(said).unwrap_or(came),
          // It is what the press has set off.
          None => Came {
            came: true,
            fault: None,
          },
        };
      }
      self.keys(click.held.up()).await?;
      if came.came {
        return Ok(found);
      }
      if host.clock().now() >= until {
        return Err(
          came
            .fault
            .unwrap_or_else(|| Fault::new("It went away as it was pressed.")),
        );
      }
      self.follow(host).await?;
    }
  }

  pub async fn hover(&mut self, host: &dyn Host, target: &Target, limit: Option<Duration>) -> Result<(), Fault> {
    self.is_a_page()?;
    let ready = format!("ready({}, false)", self.meant(target));
    let found: Ready = self.patiently(host, Self::until(host, limit), &ready).await?;
    self.mouse("mouseMoved", (found.x, found.y), json!({})).await?;
    self.settle(host).await
  }

  pub async fn wheel(&mut self, host: &dyn Host, right: f64, down: f64) -> Result<(), Fault> {
    self.arrive(host, Self::until(host, None)).await?;
    self.is_a_page()?;
    let place = match self.mouse {
      Some(place) => place,
      None => {
        let middle: Value = self.inside("middle()").await?;
        let side = |name: &str| middle[name].as_f64().unwrap_or(1.0);
        (side("x"), side("y"))
      }
    };
    let turn = json!({"deltaX": right, "deltaY": down});
    self.mouse("mouseWheel", place, turn).await?;
    self.settle(host).await
  }

  /// `None` presses where the page has the focus.
  pub async fn press(
    &mut self,
    host: &dyn Host,
    target: Option<&Target>,
    keys: &Pressed,
    limit: Option<Duration>,
  ) -> Result<(), Fault> {
    let until = Self::until(host, limit);
    self.arrive(host, until).await?;
    self.is_a_page()?;
    if let Some(target) = target {
      let focus = format!("focus({})", self.meant(target));
      let _: IgnoredAny = self.patiently(host, until, &focus).await?;
    }
    self.keys(keys.events()).await?;
    self.settle(host).await
  }

  pub async fn fill(
    &mut self,
    host: &dyn Host,
    target: &Target,
    text: &str,
    limit: Option<Duration>,
  ) -> Result<(), Fault> {
    self.is_a_page()?;
    let until = Self::until(host, limit);
    let field = format!("field({})", self.meant(target));
    let Ready { number, way, .. } = self.patiently(host, until, &field).await?;
    match way {
      Some(Way::Date | Way::Slider) => {
        #[derive(Deserialize)]
        struct Steered {
          keys: Vec<String>,
        }
        let steered: Steered = self.inside(&format!("steer({number}, {})", json!(text))).await?;
        self.named_keys(&steered.keys).await?;
      }
      Some(Way::Text) if text.contains(['\n', '\r']) => {
        return Err(Fault::new(
          "The field takes one line, and the text has several. To press Enter in it, call `page.press(\"Enter\")` afterwards.",
        ));
      }
      _ => {
        let field = format!("field({number}, null)");
        self.press_on(host, &field, &Click::default(), until).await?;
        #[derive(Deserialize)]
        struct Chosen {
          #[serde(rename = "isEmpty")]
          is_empty: bool,
        }
        let chosen: Chosen = self.inside(&format!("choose({number})")).await?;
        if text.is_empty() && !chosen.is_empty {
          self.named_keys(&["Delete".into()]).await?;
        }
        self.write(text).await?;
      }
    }
    #[derive(Deserialize)]
    struct Shows {
      value: Option<String>,
    }
    self.settle(host).await?;
    let shows: Option<Shows> = self.inside(&format!("shows({number}, {})", json!(text))).await?;
    if let Some(Shows { value }) = shows {
      let now = match value {
        Some(value) => format!("It holds {} now.", super::notes::Notes::short(&value)),
        None => String::new(),
      };
      let note = format!("The page has made something else of what was written into the field {number}. {now}");
      self.notes().note(note.trim_end().into());
    }
    Ok(())
  }

  async fn named_keys(&self, names: &[String]) -> Result<(), Fault> {
    for name in names {
      let pressed = Pressed::read(name).map_err(Fault::new)?;
      self.keys(pressed.events()).await?;
    }
    Ok(())
  }

  async fn write(&self, text: &str) -> Result<(), Fault> {
    let put = |text: &str| self.input("Input.insertText", json!({"text": text}));
    if text.chars().count() > MOST_TYPED {
      return put(text).await;
    }
    for letter in text.replace("\r\n", "\n").chars() {
      // A key of its own would send the form in many a page.
      match Key::of(letter).filter(|_| letter != '\n') {
        Some(key) => self.keys(Pressed::from(key).events()).await?,
        None => put(letter.encode_utf8(&mut [0; 4])).await?,
      }
    }
    Ok(())
  }

  pub async fn choose(
    &mut self,
    host: &dyn Host,
    target: &Target,
    choices: &[Choice],
    limit: Option<Duration>,
  ) -> Result<(), Fault> {
    self.is_a_page()?;
    #[derive(Deserialize)]
    struct Options {
      number: u64,
      #[serde(default)]
      keys: Vec<String>,
      #[serde(default)]
      press: Vec<u64>,
      #[serde(default)]
      drops: bool,
    }
    let until = Self::until(host, limit);
    let wanted = json!(choices);
    let options = format!("options({}, {wanted})", self.meant(target));
    let options: Options = self.patiently(host, until, &options).await?;
    self.named_keys(&options.keys).await?;
    for (turn, option) in options.press.iter().enumerate() {
      let mut click = Click::default();
      if turn > 0 || options.drops {
        click.held = Held::read(&["Control"]).map_err(Fault::new)?;
      }
      let ready = format!("ready({option}, null, true)");
      self.press_on(host, &ready, &click, until).await?;
    }
    self.settle(host).await?;
    let _: Option<IgnoredAny> = self.inside(&format!("chosen({}, {wanted})", options.number)).await?;
    Ok(())
  }

  pub async fn give_files(
    &mut self,
    host: &dyn Host,
    target: &Target,
    files: &[PathBuf],
    limit: Option<Duration>,
  ) -> Result<(), Fault> {
    self.is_a_page()?;
    let field = format!("files({}, {})", self.meant(target), files.len() > 1);
    let field: Value = self.patiently(host, Self::until(host, limit), &field).await?;
    let element = format!("globalThis.harness.element({})", field["number"]);
    let element = async {
      let view = self.view.as_ref().map(|(_, view)| view).ok_or(CallError::Gone)?;
      let element = json!({"expression": element, "contextId": self.world(view).await?});
      view.call("Runtime.evaluate", element).await
    };
    let element = self.answered(element).await?.ok_or_else(|| self.on_its_way())??;
    let files = json!({"files": files, "objectId": element["result"]["objectId"]});
    self.input("DOM.setFileInputFiles", files).await?;
    self.settle(host).await
  }

  pub async fn wait_for(
    &mut self,
    host: &dyn Host,
    selector: &str,
    is_there: bool,
    limit: Duration,
  ) -> Result<(), Fault> {
    const TURN: Duration = Duration::from_millis(500);
    self.is_a_page()?;
    let until = host.clock().now() + limit;
    loop {
      self.arrive(host, until).await?;
      let left = until.saturating_sub(host.clock().now()).min(TURN).as_millis();
      let there: Result<IgnoredAny, _> = self
        .inside(&format!("there({}, {is_there}, {left})", json!(selector)))
        .await;
      match there {
        Err(fault) if fault.again && host.clock().now() < until => {}
        Err(fault) if fault.again => {
          let waited = format!("It was waited for {} seconds.", limit.as_secs_f32());
          return Err(Fault {
            ours: format!("{} {waited}", fault.ours),
            ..fault
          });
        }
        there => return there.map(drop),
      }
    }
  }

  /// Until it is elsewhere than `at`, which gets the address and how many documents there have been.
  pub async fn wait_for_url(
    &mut self,
    host: &dyn Host,
    wanted: &str,
    at: Option<(String, u64)>,
    until: Duration,
  ) -> Result<(String, u64), Fault> {
    loop {
      self.follow(host).await?;
      let view = self.view()?;
      let mut seen = view.seen.subscribe();
      let now = {
        let seen = seen.borrow_and_update();
        (seen.address.clone(), seen.documents_shown)
      };
      if at.as_ref() != Some(&now) {
        return Ok(now);
      }
      tokio::select! {
        changed = seen.changed() => changed.map_err(|_| super::BrowserError::Gone)?,
        () = host.clock().reaches(until) => {
          return Err(Fault::with(
            format!("The page did not get to `{wanted}` in time."),
            format!("It is at {} still.", super::begin(&now.0)),
          ));
        }
      }
    }
  }

  pub async fn wait(&mut self, host: &dyn Host, long: Duration) -> Result<(), Fault> {
    let until = host.clock().now() + long;
    loop {
      if self.view.is_none() {
        host.clock().reaches(until).await;
        return Ok(());
      }
      self.follow(host).await?;
      let mut seen = self.view()?.seen.subscribe();
      seen.mark_unchanged();
      tokio::select! {
        changed = seen.changed() => changed.map_err(|_| super::BrowserError::Gone)?,
        () = host.clock().reaches(until) => return Ok(()),
      }
    }
  }

  pub async fn set_size(&mut self, host: &dyn Host, size: (u32, u32)) -> Result<(), Fault> {
    self.size = size;
    if self.view.is_none() {
      return Ok(());
    }
    self.arrive(host, Self::until(host, None)).await?;
    self.resize().await?;
    self.mouse = None;
    self.settle(host).await
  }

  pub async fn picture(&mut self, host: &dyn Host, of: Picture<'_>) -> Result<Taken, Fault> {
    const HIGHEST: f64 = 8_000.0;
    const WIDEST: f64 = 4_000.0;
    self.arrive(host, Self::until(host, None)).await?;
    self.is_a_page()?;
    #[derive(Deserialize)]
    struct Part {
      #[serde(default)]
      x: f64,
      #[serde(default)]
      y: f64,
      width: f64,
      height: f64,
    }
    let part: Option<Part> = match of {
      Picture::Window => {
        // A page that answers nothing would not be drawn either.
        let _: IgnoredAny = self.inside("size()").await?;
        None
      }
      Picture::Page => Some(self.inside("size()").await?),
      Picture::Of(target) => {
        let frame = format!("placeOnPage({})", self.meant(target));
        Some(self.patiently(host, Self::until(host, None), &frame).await?)
      }
    };
    let is_cut = part
      .as_ref()
      .is_some_and(|part| part.height > HIGHEST || part.width > WIDEST);
    let mut take = json!({"format": "png"});
    if let Some(Part { x, y, width, height }) = part {
      let (width, height) = (width.clamp(1.0, WIDEST), height.clamp(1.0, HIGHEST));
      take["clip"] = json!({"x": x, "y": y, "width": width, "height": height, "scale": 1});
      take["captureBeyondViewport"] = true.into();
    }
    let view = self.view()?;
    let Ok(taken) = timeout(ANSWERING, view.call("Page.captureScreenshot", take)).await else {
      view.interrupt();
      return Err(busy());
    };
    let png = BASE64_STANDARD.decode(text(&taken?, "data"));
    let png = png.map_err(|error| Fault::new(format!("The picture came broken: {error}.")))?;
    Ok(Taken { png, is_cut })
  }

  /// In the page itself, among its own scripts. What comes back has been through JSON.
  pub async fn evaluate(&mut self, host: &dyn Host, what: &Source, arguments: &[Value]) -> Result<Value, Fault> {
    const LIMIT: Duration = Duration::from_secs(10);
    const GROUP: &str = "evaluate";
    self.arrive(host, Self::until(host, None)).await?;
    self.is_a_page()?;
    let view = self.view()?;
    let work = async {
      let (expression, is_function) = match what {
        Source::Function(function) => (format!("({function}\n)"), true),
        Source::Expression(expression) => (expression.clone(), false),
      };
      let made = json!({"expression": expression, "awaitPromise": !is_function, "objectGroup": GROUP});
      let made = view.call("Runtime.evaluate", made).await?;
      failed(&made)?;
      let made = match made["result"]["objectId"].as_str() {
        Some(object) => json!({"objectId": object}),
        None => match made["result"]["unserializableValue"].as_str() {
          Some(value) => json!({"unserializableValue": value}),
          None => json!({"value": made["result"]["value"]}),
        },
      };
      let page = view.call(
        "Runtime.evaluate",
        json!({"expression": "globalThis", "objectGroup": GROUP}),
      );
      let page = text(&page.await?["result"], "objectId");
      let mut given = vec![made, json!({"value": is_function}), json!({"value": MOST_RETURNED})];
      given.extend(arguments.iter().map(|argument| json!({"value": argument})));
      let taken = json!({
        "functionDeclaration": TAKE,
        "objectId": page,
        "arguments": given,
        "awaitPromise": true,
        "returnByValue": true,
      });
      let taken = view.call("Runtime.callFunctionOn", taken).await?;
      failed(&taken)?;
      match &taken["result"]["value"] {
        Value::String(json) => Ok(serde_json::from_str(json).unwrap_or_default()),
        Value::Bool(true) => Err(Fault::new(
          "The function gives an element of the page, which cannot be handed over. Give what you want of it, such as \
           its `textContent`.",
        )),
        Value::Bool(false) => Err(Fault::new(format!(
          "The function gives more than {} KB. Give only the part that you need.",
          MOST_RETURNED / 1024
        ))),
        _ => Ok(Value::Null),
      }
    };
    let ran = timeout(LIMIT, work).await;
    drop(view.call("Runtime.releaseObjectGroup", json!({"objectGroup": GROUP})));
    let ran = match ran {
      Ok(ran) => ran,
      Err(_) if self.goes_to().is_some() => Err(self.on_its_way()),
      Err(_) => {
        self.view()?.interrupt();
        Err(Fault::new(format!(
          "The function did not end within {} seconds, so it was stopped.",
          LIMIT.as_secs()
        )))
      }
    };
    if ran.is_ok() && self.is_leaving() {
      self.settle(host).await?;
    }
    ran
  }

  pub(super) fn is_leaving(&self) -> bool {
    let seen = self.view.as_ref().map(|(_, view)| view.seen.borrow());
    seen.is_some_and(|seen| seen.leaving.is_some() || seen.wants.is_some())
  }
}

const MOST_RETURNED: usize = 1024 * 1024;

/// Only a text of ours comes back, whatever the page has made of its functions.
const TAKE: &str = r#"async function (made, isFunction, most, ...given) {
  const value = isFunction ? await made(...given) : made;
  if (value instanceof Node) return true;
  const text = JSON.stringify(value);
  if (typeof text !== "string") return null;
  return text.length <= most ? text : false;
}"#;

fn failed(ran: &Value) -> Result<(), Fault> {
  let Some(wrong) = ran.get("exceptionDetails") else {
    return Ok(());
  };
  let thrown = &wrong["exception"];
  let said = thrown["description"].as_str().or(thrown["value"].as_str());
  let said = said.map_or_else(|| thrown["value"].to_string(), Into::into);
  let said = said.lines().next().unwrap_or_default().to_owned();
  Err(Fault::with(
    "The function failed in the page.",
    &said[..said.floor_char_boundary(1_000)],
  ))
}
