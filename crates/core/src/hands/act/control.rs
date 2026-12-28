use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::UI::Accessibility::{
  ExpandCollapseState_Collapsed, ExpandCollapseState_Expanded, ExpandCollapseState_LeafNode, IUIAutomationElement,
  IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern, IUIAutomationItemContainerPattern,
  IUIAutomationRangeValuePattern, IUIAutomationScrollPattern, IUIAutomationSelectionItemPattern,
  IUIAutomationTogglePattern, IUIAutomationValuePattern, IUIAutomationVirtualizedItemPattern, PropertyConditionFlags,
  PropertyConditionFlags_IgnoreCase, PropertyConditionFlags_None, ScrollAmount, ScrollAmount_NoAmount,
  ScrollAmount_SmallDecrement, ScrollAmount_SmallIncrement, TreeScope_Descendants, UIA_CONTROLTYPE_ID,
  UIA_ComboBoxControlTypeId, UIA_DataGridControlTypeId, UIA_DataItemControlTypeId, UIA_E_ELEMENTNOTAVAILABLE,
  UIA_E_ELEMENTNOTENABLED, UIA_E_TIMEOUT, UIA_ExpandCollapsePatternId, UIA_InvokePatternId,
  UIA_IsSelectionItemPatternAvailablePropertyId, UIA_ItemContainerPatternId, UIA_ListControlTypeId,
  UIA_ListItemControlTypeId, UIA_NamePropertyId, UIA_RadioButtonControlTypeId, UIA_RangeValuePatternId,
  UIA_ScrollPatternId, UIA_SelectionItemPatternId, UIA_TabItemControlTypeId, UIA_TogglePatternId,
  UIA_TreeControlTypeId, UIA_TreeItemControlTypeId, UIA_ValuePatternId, UIA_VirtualizedItemPatternId,
};
use windows::core::{self, BSTR};

use super::automation::{ANCESTORS, Automation};
use super::{NAMES_TOLD, OFF, ONLY_A_NUMBER, READ_ONLY, Went, lines, not_among, out_of_range};
use crate::hands::Trouble;
use crate::hands::patience::Free;
use crate::hands::stop::View;

const NO_VALUE: &str = "Its value cannot be set. Use `press`, `click` or `type` for it.";
const AT_ITS_END: &str = "It is at its end already, so nothing scrolls further that way.";
/// A person turns a wheel by one notch and moves a text by as many lines.
const LINES: i32 = 3;
pub const NOT_BY_CONTROL: &str = "It does not scroll that way.";
/// Nobody hears it any more.
const GIVEN_UP: &str = "It was given up.";

pub enum Failed {
  NothingDone(Trouble),
  Halfway(Trouble),
}

/// Whoever asks an app gives up after a while, and tells how it went. What the app was not asked by then must not be done any
/// more: it would come in between the next actions.
#[derive(Clone, Default)]
pub struct Leave(Arc<Mutex<Progress>>);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Progress {
  #[default]
  NothingDone,
  Begun,
  GivenUp,
}

impl Leave {
  fn scroll(&self, view: &View, mut line: impl FnMut() -> Result<(), Failed>) -> Result<(), Failed> {
    for _ in 0..LINES {
      self.run(view, &mut line)??;
    }
    Ok(())
  }

  fn run<T>(&self, view: &View, deed: impl FnOnce() -> T) -> Result<T, Failed> {
    view.check().map_err(|why| {
      if self.has_begun() {
        Failed::Halfway(why)
      } else {
        Failed::NothingDone(why)
      }
    })?;
    if !self.begin() {
      return Err(refused(GIVEN_UP));
    }
    Ok(deed())
  }

  pub fn begin(&self) -> bool {
    let mut progress = self.progress();
    if *progress != Progress::GivenUp {
      *progress = Progress::Begun;
    }
    *progress == Progress::Begun
  }

  pub fn has_begun(&self) -> bool {
    *self.progress() == Progress::Begun
  }

  pub fn give_up(&self) -> GaveUp {
    match mem::replace(&mut *self.progress(), Progress::GivenUp) {
      Progress::Begun => GaveUp::Halfway,
      _ => GaveUp::BeforeAnything,
    }
  }

  fn progress(&self) -> MutexGuard<'_, Progress> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaveUp {
  BeforeAnything,
  Halfway,
}

#[derive(Clone)]
pub struct Asked {
  pub view: View,
  pub element: Free<IUIAutomationElement>,
  pub automation: Automation,
  pub app: String,
  pub leave: Leave,
}

pub type Scroller = Free<IUIAutomationScrollPattern>;

enum Choice {
  Chosen(Went),
  OnlyThese(Vec<String>),
}

#[derive(Clone, Copy)]
enum Way {
  Invoke,
  Tick,
  Open,
  Choose,
}

impl Asked {
  pub fn press(&self) -> Result<Went, Failed> {
    let kind = self.kind_if_on()?;
    let is_one_of_many = [
      UIA_ListItemControlTypeId,
      UIA_TreeItemControlTypeId,
      UIA_DataItemControlTypeId,
      UIA_TabItemControlTypeId,
      UIA_RadioButtonControlTypeId,
    ]
    .contains(&kind);
    // One of many is chosen by a press. Explorer would open the file if it were invoked.
    let ways = match is_one_of_many {
      true => [Way::Choose, Way::Invoke, Way::Tick, Way::Open],
      false => [Way::Invoke, Way::Tick, Way::Open, Way::Choose],
    };
    for way in ways {
      if let Some(went) = self.press_if_it_offers(way) {
        return went;
      }
    }
    Err(refused("It has nothing that can be pressed. Use `click` for it."))
  }

  fn press_if_it_offers(&self, way: Way) -> Option<Result<Went, Failed>> {
    let element = &*self.element;
    // SAFETY: only calls of COM.
    unsafe {
      Some(match way {
        Way::Invoke => {
          let invoke: IUIAutomationInvokePattern = element.GetCurrentPatternAs(UIA_InvokePatternId).ok()?;
          self.does(|| invoke.Invoke()).map(|()| Went::NotTold)
        }
        Way::Tick => {
          let tick: IUIAutomationTogglePattern = element.GetCurrentPatternAs(UIA_TogglePatternId).ok()?;
          let before = tick.CurrentToggleState().ok()?;
          let ticked = self.does(|| tick.Toggle());
          ticked.map(|()| Went::arrived_if(tick.CurrentToggleState().is_ok_and(|now| now != before)))
        }
        Way::Open => {
          let open: IUIAutomationExpandCollapsePattern =
            element.GetCurrentPatternAs(UIA_ExpandCollapsePatternId).ok()?;
          let before = open.CurrentExpandCollapseState().ok()?;
          if before == ExpandCollapseState_LeafNode {
            return None;
          }
          let opened = self.does(|| match before == ExpandCollapseState_Expanded {
            true => open.Collapse(),
            false => open.Expand(),
          });
          opened.map(|()| Went::arrived_if(open.CurrentExpandCollapseState().is_ok_and(|now| now != before)))
        }
        Way::Choose => {
          let choose: IUIAutomationSelectionItemPattern =
            element.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok()?;
          let chosen = self.does(|| choose.Select());
          chosen.map(|()| Went::arrived_if(choose.CurrentIsSelected().is_ok_and(|is| is.as_bool())))
        }
      })
    }
  }

  pub fn set(&self, value: &str) -> Result<Went, Failed> {
    let kind = self.kind_if_on()?;
    let is_list = [
      UIA_ComboBoxControlTypeId,
      UIA_ListControlTypeId,
      UIA_TreeControlTypeId,
      UIA_DataGridControlTypeId,
    ]
    .contains(&kind);
    let mut others = Vec::new();
    if is_list {
      match self.choose(value)? {
        Choice::Chosen(went) => return Ok(went),
        Choice::OnlyThese(names) => others = names,
      }
    }
    let element = &*self.element;
    // SAFETY: only calls of COM.
    let (range, field): (
      Option<IUIAutomationRangeValuePattern>,
      Option<IUIAutomationValuePattern>,
    ) = unsafe {
      (
        element.GetCurrentPatternAs(UIA_RangeValuePatternId).ok(),
        element.GetCurrentPatternAs(UIA_ValuePatternId).ok(),
      )
    };
    match (range, field, value.trim().parse()) {
      (Some(range), _, Ok(number)) => self.set_number(&range, number),
      (_, Some(field), _) => self.set_text(&field, value, others, is_list),
      (Some(_), None, Err(_)) => Err(refused(ONLY_A_NUMBER)),
      (None, None, _) => Err(takes_none(&others, NO_VALUE)),
    }
  }

  fn set_number(&self, range: &IUIAutomationRangeValuePattern, number: f64) -> Result<Went, Failed> {
    // SAFETY: only calls of COM.
    unsafe {
      if self.before(range.CurrentIsReadOnly())?.as_bool() {
        return Err(refused(READ_ONLY));
      }
      let (least, most) = (
        self.before(range.CurrentMinimum())?,
        self.before(range.CurrentMaximum())?,
      );
      if !(least..=most).contains(&number) {
        return Err(Failed::NothingDone(out_of_range(least, most)));
      }
      self.does(|| range.SetValue(number))?;
      Ok(Went::read_back_if(range.CurrentValue().is_ok_and(|now| now == number)))
    }
  }

  fn set_text(
    &self,
    field: &IUIAutomationValuePattern,
    value: &str,
    others: Vec<String>,
    is_list: bool,
  ) -> Result<Went, Failed> {
    // SAFETY: only calls of COM.
    unsafe {
      if self.before(field.CurrentIsReadOnly())?.as_bool() {
        return Err(takes_none(&others, READ_ONLY));
      }
      let text = lines(value);
      let before = lines(&self.before(field.CurrentValue())?.to_string());
      self.does(|| field.SetValue(&BSTR::from(&text)))?;
      let now = lines(&field.CurrentValue().unwrap_or_default().to_string());
      // A list that nobody can write into takes any text without a word, and stays as it was.
      match !others.is_empty() && now == before && now != text {
        true => Err(Failed::NothingDone(not_among(&others))),
        false if is_list => Ok(Went::arrived_if(now == text)),
        false => Ok(Went::read_back_if(now == text)),
      }
    }
  }

  fn choose(&self, name: &str) -> Result<Choice, Failed> {
    let element = &*self.element;
    // SAFETY: only calls of COM.
    unsafe {
      let opens: Option<IUIAutomationExpandCollapsePattern> =
        element.GetCurrentPatternAs(UIA_ExpandCollapsePatternId).ok();
      let mut item = self.item(name);
      let mut has_opened = false;
      if let (None, Some(opens)) = (&item, &opens)
        && opens.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Collapsed)
        && self.does(|| opens.Expand()).is_ok()
      {
        has_opened = true;
        item = self.item(name);
      }
      let close = || {
        if let (true, Some(opens)) = (has_opened, &opens) {
          let _ = self.does(|| opens.Collapse());
        }
      };
      let Some(item) = item else {
        let names = self.names();
        close();
        return Ok(Choice::OnlyThese(names));
      };
      let choose: core::Result<IUIAutomationSelectionItemPattern> =
        item.GetCurrentPatternAs(UIA_SelectionItemPatternId);
      let choose = self.before(choose);
      let chosen = choose.and_then(|choose| self.does(|| choose.Select()).map(|()| choose));
      close();
      let is_chosen = chosen?.CurrentIsSelected().is_ok_and(|is| is.as_bool());
      Ok(Choice::Chosen(Went::arrived_if(is_chosen)))
    }
  }

  fn item(&self, name: &str) -> Option<IUIAutomationElement> {
    let (element, all) = (&self.element, &self.automation.all);
    let named = |flags: PropertyConditionFlags| {
      // SAFETY: only calls of COM.
      unsafe {
        let named = all.CreatePropertyConditionEx(UIA_NamePropertyId, &BSTR::from(name).into(), flags)?;
        let can_be_chosen = all.CreatePropertyCondition(UIA_IsSelectionItemPatternAvailablePropertyId, &true.into())?;
        element.FindFirst(TreeScope_Descendants, &all.CreateAndCondition(&named, &can_be_chosen)?)
      }
    };
    // One far out of sight is not there yet: a long list makes only those that it shows.
    let out_of_sight = || {
      // SAFETY: only calls of COM.
      unsafe {
        let items: IUIAutomationItemContainerPattern = element.GetCurrentPatternAs(UIA_ItemContainerPatternId)?;
        let item = items.FindItemByProperty(None, UIA_NamePropertyId, &BSTR::from(name).into())?;
        let made: core::Result<IUIAutomationVirtualizedItemPattern> =
          item.GetCurrentPatternAs(UIA_VirtualizedItemPatternId);
        if let Ok(made) = made
          && self.does(|| made.Realize()).is_err()
        {
          return Err(core::Error::empty());
        }
        core::Result::Ok(item)
      }
    };
    named(PropertyConditionFlags_None)
      .or_else(|_| out_of_sight())
      .or_else(|_| named(PropertyConditionFlags_IgnoreCase))
      .ok()
  }

  fn names(&self) -> Vec<String> {
    let names = || {
      // SAFETY: only calls of COM.
      unsafe {
        let all = &self.automation.all;
        let can_be_chosen = all.CreatePropertyCondition(UIA_IsSelectionItemPatternAvailablePropertyId, &true.into())?;
        let items = self.element.FindAll(TreeScope_Descendants, &can_be_chosen)?;
        let names =
          (0..items.Length()?.min(NAMES_TOLD as i32)).map(|at| Ok(items.GetElement(at)?.CurrentName()?.to_string()));
        names.collect::<core::Result<Vec<_>>>()
      }
    };
    names().unwrap_or_default()
  }

  /// By one notch, and `found` is the same for all of them: at its end the list around it would go on scrolling.
  pub fn scroll(&self, found: &OnceLock<Scroller>, down: i32, right: i32) -> Result<Went, Failed> {
    let scroll = match found.get() {
      Some(scroller) => scroller,
      None => {
        let scroller = self.scroller(down, right)?;
        found.get_or_init(|| scroller)
      }
    };
    // SAFETY: only calls of COM.
    let place = || unsafe {
      (
        scroll.CurrentHorizontalScrollPercent().ok(),
        scroll.CurrentVerticalScrollPercent().ok(),
      )
    };
    let before = place();
    self.leave.scroll(&self.view, || {
      // SAFETY: only calls of COM.
      let turned = self.result(unsafe { scroll.Scroll(amount(right), amount(down)) });
      turned.map_err(|failed| match failed {
        // It says that it scrolls, and does not.
        Failed::Halfway(Trouble::Refused(_)) if place() == before => refused(NOT_BY_CONTROL),
        failed => failed,
      })
    })?;
    Ok(Went::arrived_if(place() != before))
  }

  fn scroller(&self, down: i32, right: i32) -> Result<Scroller, Failed> {
    let mut is_at_its_end = false;
    let mut at = Some((*self.element).clone());
    for _ in 0..ANCESTORS {
      let Some(element) = at else { break };
      // SAFETY: only calls of COM.
      unsafe {
        if let Ok(scroll) = element.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId) {
          let ways = [
            (
              down,
              scroll.CurrentVerticallyScrollable(),
              scroll.CurrentVerticalScrollPercent(),
            ),
            (
              right,
              scroll.CurrentHorizontallyScrollable(),
              scroll.CurrentHorizontalScrollPercent(),
            ),
          ];
          let ways = ways
            .into_iter()
            .filter(|(notches, can, _)| *notches != 0 && can.as_ref().is_ok_and(|can| can.as_bool()));
          let ends: Vec<_> = ways
            .map(|(notches, _, at)| at.is_ok_and(|at| if notches > 0 { at >= 100.0 } else { at <= 0.0 }))
            .collect();
          is_at_its_end |= ends.contains(&true);
          if ends.contains(&false) {
            return Ok(Free::new(scroll));
          }
        }
        at = self
          .automation
          .all
          .ControlViewWalker()
          .and_then(|tree| tree.GetParentElement(&element))
          .ok();
      }
    }
    Err(refused(if is_at_its_end { AT_ITS_END } else { NOT_BY_CONTROL }))
  }

  fn kind_if_on(&self) -> Result<UIA_CONTROLTYPE_ID, Failed> {
    // SAFETY: only calls of COM.
    unsafe {
      match self.before(self.element.CurrentIsEnabled())?.as_bool() {
        true => self.before(self.element.CurrentControlType()),
        false => Err(refused(OFF)),
      }
    }
  }

  fn before<T>(&self, asked: core::Result<T>) -> Result<T, Failed> {
    asked.map_err(|error| Failed::NothingDone(self.trouble(&error)))
  }

  fn does<T>(&self, deed: impl FnOnce() -> core::Result<T>) -> Result<T, Failed> {
    self.result(self.leave.run(&self.view, deed)?)
  }

  fn result<T>(&self, result: core::Result<T>) -> Result<T, Failed> {
    result.map_err(|error| match error.code().0 as u32 == UIA_E_ELEMENTNOTENABLED {
      true => refused(OFF),
      false => Failed::Halfway(self.trouble(&error)),
    })
  }

  fn trouble(&self, error: &core::Error) -> Trouble {
    let app = self.app.clone();
    match error.code().0 as u32 {
      UIA_E_ELEMENTNOTAVAILABLE => Trouble::Changed,
      UIA_E_TIMEOUT => Trouble::Hangs { app },
      _ => Trouble::Refused(format!("{app} did not take it: {}", error.message().trim())),
    }
  }
}

fn takes_none(others: &[String], why: &str) -> Failed {
  match others.is_empty() {
    true => refused(why),
    false => Failed::NothingDone(not_among(others)),
  }
}

fn refused(why: &str) -> Failed {
  Failed::NothingDone(Trouble::Refused(why.into()))
}

fn amount(notch: i32) -> ScrollAmount {
  match notch {
    0 => ScrollAmount_NoAmount,
    1.. => ScrollAmount_SmallIncrement,
    _ => ScrollAmount_SmallDecrement,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hands_stop_scrolling_a_control_when_the_sign_disappears_or_esc_is_pressed() {
    use crate::hands::{Stop, Why};

    for after in [1, LINES] {
      let stop = Stop::never();
      let view = stop.view();
      let mut count = 0;
      let mut scroll = || {
        count += 1;
        if count == after {
          stop.watched(false);
        }
        Ok(())
      };
      let result = super::super::notches(80, 0).try_for_each(|_| {
        let leave = Leave::default();
        leave.scroll(&view, &mut scroll)
      });
      assert!(matches!(
        result,
        Err(Failed::NothingDone(Trouble::Changed) | Failed::Halfway(Trouble::Changed))
      ));
      assert_eq!(count, after);
      stop.watched(true);
      let leave = Leave::default();
      assert!(leave.run(&view, || count += 1).is_err());
      let fresh = stop.view();
      stop.now(Why::Esc);
      assert!(matches!(
        leave.run(&fresh, || count += 1),
        Err(Failed::NothingDone(Trouble::Stopped(Why::Esc)))
      ));
      assert_eq!(count, after);
    }
  }

  #[test]
  fn hands_do_nothing_more_once_they_have_given_up() {
    let leave = Leave::default();
    assert!(leave.begin() && leave.begin());
    assert_eq!(leave.give_up(), GaveUp::Halfway);
    assert!(!leave.begin());

    let leave = Leave::default();
    assert_eq!(leave.give_up(), GaveUp::BeforeAnything);
    assert!(!leave.begin());
  }
}
