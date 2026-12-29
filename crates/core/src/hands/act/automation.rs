use std::time::Duration;

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{
  CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationCacheRequest, IUIAutomationElement,
  IUIAutomationTextPattern, IUIAutomationValuePattern, UIA_E_TIMEOUT, UIA_IsPasswordPropertyId, UIA_TextPatternId,
  UIA_ValuePatternId,
};
use windows::core::{self, BOOL, Interface};

use super::hangs;
use crate::hands::patience::{Free, LONGEST_ANSWER, within};
use crate::hands::{App, Handle, Stop, Trouble, window};

const LONGEST: u32 = 3_000; // milliseconds
const LONGEST_READ: Duration = Duration::from_secs(1);
const LONGEST_TEXT: usize = 100_000;
pub const ANCESTORS: usize = 24;

/// A slow app takes seconds for each answer, and many are asked for one press. So whoever waits for one hears a stop.
#[derive(Clone)]
pub struct Automation {
  pub all: Free<IUIAutomation>,
  password: Free<IUIAutomationCacheRequest>,
  stop: Stop,
}

impl Automation {
  pub fn new(stop: Stop) -> Result<Self, Trouble> {
    Self::begin(stop)
      .map_err(|error| Trouble::Refused(format!("Windows does not let us into the controls of apps: {error}")))
  }

  fn begin(stop: Stop) -> core::Result<Self> {
    // SAFETY: only calls of COM, on an object that is ours.
    unsafe {
      let all: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
      let how: IUIAutomation2 = all.cast()?;
      // Otherwise a press gives the app the focus, which is the person's.
      how.SetAutoSetFocus(false)?;
      how.SetConnectionTimeout(LONGEST)?;
      how.SetTransactionTimeout(LONGEST)?;
      let password = all.CreateCacheRequest()?;
      password.AddProperty(UIA_IsPasswordPropertyId)?;
      Ok(Self {
        all: Free::new(all),
        password: Free::new(password),
        stop,
      })
    }
  }

  /// `None` if it is gone or does not say.
  fn ask<T: Send + 'static>(
    &self,
    app: &App,
    element: &IUIAutomationElement,
    question: impl FnOnce(&IUIAutomationElement) -> core::Result<T> + Send + 'static,
  ) -> Result<Option<T>, Trouble> {
    let element = Free::new(element.clone());
    let answer = within(LONGEST_ANSWER, &self.stop, move || {
      question(&element).map_err(|error| error.code().0 as u32)
    });
    match answer {
      Some(Ok(answer)) => Ok(Some(answer)),
      Some(Err(UIA_E_TIMEOUT)) => Err(hangs(app)),
      Some(Err(_)) => Ok(None),
      None => {
        self.stop.check()?;
        Err(hangs(app))
      }
    }
  }

  pub fn window_of(&self, app: &App, element: &IUIAutomationElement) -> Result<Option<Handle>, Trouble> {
    self.ask(app, element, own_window).map(Option::flatten)
  }

  pub fn window_around(&self, app: &App, element: &IUIAutomationElement) -> Result<Option<Handle>, Trouble> {
    let mut at = element.clone();
    for _ in 0..ANCESTORS {
      let all = self.all.clone();
      let next = self.ask(app, &at, move |at| {
        // SAFETY: only calls of COM.
        let around = unsafe { all.ControlViewWalker()?.GetParentElement(at) }?;
        let window = own_window(&around)?;
        Ok(Free::new((around, window)))
      })?;
      match next.map(Free::take) {
        Some((around, None)) => at = around,
        next => return Ok(next.and_then(|(_, window)| window)),
      }
    }
    Ok(None)
  }

  pub fn name(&self, app: &App, element: &IUIAutomationElement) -> Result<String, Trouble> {
    // SAFETY: only calls of COM.
    let name = self.ask(app, element, |element| {
      Ok(unsafe { element.CurrentName() }?.to_string())
    });
    name.map(Option::unwrap_or_default)
  }

  pub fn is_on(&self, app: &App, element: &IUIAutomationElement) -> Result<bool, Trouble> {
    // SAFETY: only calls of COM.
    self.is(app, element, |element| unsafe { element.CurrentIsEnabled() })
  }

  pub fn is_password(&self, app: &App, element: &IUIAutomationElement) -> Result<bool, Trouble> {
    // SAFETY: only calls of COM.
    self.is(app, element, |element| unsafe { element.CurrentIsPassword() })
  }

  pub fn is_out_of_sight(&self, app: &App, element: &IUIAutomationElement) -> Result<bool, Trouble> {
    // SAFETY: only calls of COM.
    self.is(app, element, |element| unsafe { element.CurrentIsOffscreen() })
  }

  fn is(
    &self,
    app: &App,
    element: &IUIAutomationElement,
    question: fn(&IUIAutomationElement) -> core::Result<BOOL>,
  ) -> Result<bool, Trouble> {
    let answer = self.ask(app, element, question)?;
    Ok(answer.is_some_and(|is| is.as_bool()))
  }

  /// `None` as well if it takes long, if there is more than we take, and for a password.
  pub fn text(&self, element: &IUIAutomationElement) -> Option<String> {
    self.text_and_selected(element).map(|(text, _)| text)
  }

  /// What is selected is `None` where the app does not say, and empty where nothing is.
  pub fn text_and_selected(&self, element: &IUIAutomationElement) -> Option<(String, Option<String>)> {
    let element = Free::new(element.clone());
    within(LONGEST_READ, &self.stop, move || text_in(&element).ok().flatten()).flatten()
  }

  pub fn focused(&self, last: Option<IUIAutomationElement>) -> Option<Focused> {
    let (all, password) = (self.all.clone(), self.password.clone());
    let last = last.map(Free::new);
    let focused = within(LONGEST_ANSWER, &self.stop, move || {
      // SAFETY: only calls of COM.
      let focused = unsafe {
        let element = all.GetFocusedElementBuildCache(&*password).ok()?;
        let is_same = |last: Free<_>| all.CompareElements(&*last, &element);
        Focused {
          is_password: element.CachedIsPassword().ok()?.as_bool(),
          is_as_before: last.is_some_and(|last| is_same(last).is_ok_and(|is| is.as_bool())),
          element,
        }
      };
      Some(Free::new(focused))
    });
    focused.flatten().map(Free::take)
  }
}

pub struct Focused {
  pub element: IUIAutomationElement,
  pub is_password: bool,
  pub is_as_before: bool,
}

fn text_in(element: &IUIAutomationElement) -> core::Result<Option<(String, Option<String>)>> {
  // SAFETY: only calls of COM.
  let (text, selected) = unsafe {
    if element.CurrentIsPassword()?.as_bool() {
      return Ok(None);
    }
    match element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
      Ok(pattern) => (
        pattern.DocumentRange()?.GetText(LONGEST_TEXT as i32 + 1)?,
        selected_in(&pattern).ok(),
      ),
      Err(_) => {
        let pattern: IUIAutomationValuePattern = element.GetCurrentPatternAs(UIA_ValuePatternId)?;
        (pattern.CurrentValue()?, None)
      }
    }
  };
  Ok((text.len() <= LONGEST_TEXT).then(|| (String::from_utf16_lossy(&text), selected.flatten())))
}

fn selected_in(pattern: &IUIAutomationTextPattern) -> core::Result<Option<String>> {
  // SAFETY: only calls of COM.
  let selected = unsafe {
    let all = pattern.GetSelection()?;
    if all.Length()? != 1 {
      return Ok(None);
    }
    all.GetElement(0)?.GetText(LONGEST_TEXT as i32 + 1)?
  };
  Ok(Some(String::from_utf16_lossy(&selected)))
}

fn own_window(element: &IUIAutomationElement) -> core::Result<Option<Handle>> {
  // SAFETY: only calls of COM.
  unsafe { element.CurrentNativeWindowHandle() }.map(window::known)
}
