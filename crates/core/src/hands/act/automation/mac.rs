use crate::hands::act::hangs;
use crate::hands::look::Element;
use crate::hands::mac::ax::{self, Answer, Fault};
use crate::hands::mac::server;
use crate::hands::window::front_process;
use crate::hands::{App, Handle, Stop, Trouble};

const LONGEST_TEXT: usize = 100_000;
const PASSWORD: &str = "AXSecureTextField";
pub const ANCESTORS: usize = 24;

/// Each question ends by itself after a while, and whoever waits for one hears a stop before the next.
#[derive(Clone)]
pub struct Automation {
  stop: Stop,
}

pub struct Focused {
  pub element: Element,
  pub is_password: bool,
  pub is_as_before: bool,
}

impl Automation {
  pub fn new(stop: Stop) -> Result<Self, Trouble> {
    Ok(Self { stop })
  }

  /// `None` if it is gone or does not say.
  fn ask<T>(&self, app: &App, answer: impl FnOnce() -> Answer<T>) -> Result<Option<T>, Trouble> {
    self.stop.check()?;
    match answer() {
      Ok(answer) => Ok(Some(answer)),
      Err(Fault::Late) => {
        self.stop.check()?;
        Err(hangs(app))
      }
      Err(_) => Ok(None),
    }
  }

  /// No control has a window of its own here.
  pub fn window_of(&self, _: &App, _: &Element) -> Result<Option<Handle>, Trouble> {
    Ok(None)
  }

  pub fn window_around(&self, _: &App, _: &Element) -> Result<Option<Handle>, Trouble> {
    Ok(None)
  }

  pub fn name(&self, app: &App, element: &Element) -> Result<String, Trouble> {
    let name = self.ask(app, || element.get("AXTitle"))?;
    Ok(name.and_then(|name| name.text()).unwrap_or_default())
  }

  pub fn is_on(&self, app: &App, element: &Element) -> Result<bool, Trouble> {
    let is_on = self.ask(app, || element.get("AXEnabled"))?;
    // What cannot be switched off does not say that it is on.
    Ok(is_on.and_then(|is_on| is_on.flag()) != Some(false))
  }

  pub fn is_password(&self, app: &App, element: &Element) -> Result<bool, Trouble> {
    self.ask(app, || is_password(element)).map(|is| is == Some(true))
  }

  /// `None` if it does not have the focus itself, for then something inside it may.
  pub fn is_password_with_the_focus(&self, app: &App, element: &Element) -> Result<Option<bool>, Trouble> {
    let has_focus = self.ask(app, || element.get("AXFocused"))?.and_then(|has| has.flag());
    match has_focus {
      Some(true) => Ok(Some(self.is_password(app, element)? || is_typing_kept_secret())),
      _ => Ok(None),
    }
  }

  /// A look knows it by the places of all that lies around it.
  pub fn is_out_of_sight(&self, _: &App, _: &Element) -> Result<bool, Trouble> {
    Ok(false)
  }

  /// `None` as well if there is more than we take, and for a password.
  pub fn text(&self, element: &Element) -> Option<String> {
    self.read(element, "AXValue")
  }

  /// Empty where nothing is selected, and `None` where the app does not say.
  pub fn selected(&self, element: &Element) -> Option<String> {
    self.read(element, "AXSelectedText")
  }

  fn read(&self, element: &Element, what: &str) -> Option<String> {
    self.stop.check().ok()?;
    let is_secret = is_password(element).ok()?;
    let text = if is_secret { None } else { element.text(what) };
    text.filter(|text| text.len() <= LONGEST_TEXT)
  }

  pub fn focused(&self, last: Option<Element>) -> Option<Focused> {
    self.stop.check().ok()?;
    let element = ax::app(front_process()?)?.element("AXFocusedUIElement")?;
    Some(Focused {
      is_password: is_password(&element).ok()? || is_typing_kept_secret(),
      is_as_before: last.is_some_and(|last| last == element),
      element,
    })
  }
}

pub fn is_password(element: &Element) -> Answer<bool> {
  match element.get("AXSubrole") {
    Ok(subrole) => Ok(subrole.text().as_deref() == Some(PASSWORD)),
    Err(Fault::HasNone | Fault::Other(_)) => Ok(false),
    Err(fault) => Err(fault),
  }
}

/// An app that takes a password has macOS keep it from all others, also where its field looks like any other.
fn is_typing_kept_secret() -> bool {
  let whose = server::session().and_then(|session| session.number("kCGSSessionSecureInputPID"));
  whose.is_some_and(|whose| front_process().map(f64::from) == Some(whose))
}
