use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Ole::SafeArrayDestroy;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Error, HRESULT, Interface, Result};

use super::super::patience::{Free, within};
use super::super::{Handle, Offer, Stop, Trouble, has, window};
use super::tree::Raw;

pub const USUAL_LIMITS: Limits = Limits {
  controls: 5000,
  // Edge tells of 2,400 controls in 0.2 seconds.
  at_once: Duration::from_secs(2),
  one_by_one: Duration::from_millis(1500),
  whole_reading: Duration::from_secs(5),
  slow_for: Duration::from_secs(10),
};
/// An app that is only slow answers each question in time, the last one too. So this is longer than that takes.
const LAST_ANSWER: Duration = Duration::from_secs(3);
/// Longer ones are cut. They are kept for each mark, and an open file can have megabytes.
const LONGEST_VALUE: usize = 64 * 1024;
/// In units of UTF-16. Of a field of Win32, the old rich ones first, UI Automation gives no more as its value, and does not
/// say that there is more.
const CUT_BY_WINDOWS: [usize; 2] = [4095, 4096];
/// To find all that have a value, an app goes through each of its controls once more. So those that it tells of in this time are
/// asked one by one.
const FEW_VALUES: Duration = Duration::from_millis(100);
/// Each costs a question of its own.
const MOST_READ_AS_TEXT: usize = 8;

const ASKED: [UIA_PROPERTY_ID; 28] = [
  UIA_RuntimeIdPropertyId,
  UIA_ControlTypePropertyId,
  UIA_NamePropertyId,
  UIA_AutomationIdPropertyId,
  UIA_BoundingRectanglePropertyId,
  UIA_IsEnabledPropertyId,
  UIA_IsOffscreenPropertyId,
  UIA_IsPasswordPropertyId,
  UIA_HasKeyboardFocusPropertyId,
  UIA_NativeWindowHandlePropertyId,
  UIA_IsInvokePatternAvailablePropertyId,
  UIA_IsTogglePatternAvailablePropertyId,
  UIA_IsExpandCollapsePatternAvailablePropertyId,
  UIA_IsSelectionItemPatternAvailablePropertyId,
  UIA_IsValuePatternAvailablePropertyId,
  UIA_IsRangeValuePatternAvailablePropertyId,
  UIA_IsScrollPatternAvailablePropertyId,
  UIA_ToggleToggleStatePropertyId,
  UIA_ExpandCollapseExpandCollapseStatePropertyId,
  UIA_SelectionItemIsSelectedPropertyId,
  UIA_ValueIsReadOnlyPropertyId,
  UIA_RangeValueIsReadOnlyPropertyId,
  UIA_RangeValueMinimumPropertyId,
  UIA_RangeValueMaximumPropertyId,
  UIA_ScrollHorizontallyScrollablePropertyId,
  UIA_ScrollVerticallyScrollablePropertyId,
  UIA_ScrollHorizontalScrollPercentPropertyId,
  UIA_ScrollVerticalScrollPercentPropertyId,
];

#[derive(Clone, Copy)]
pub struct Limits {
  pub controls: usize,
  pub at_once: Duration,
  pub one_by_one: Duration,
  /// With menus and all that was looked inside. What is not asked by then is missing in it.
  pub whole_reading: Duration,
  /// Then it is asked for all at once again, for it can have been busy only for a moment. Step by step a large window is never
  /// read to its end.
  pub slow_for: Duration,
}

#[derive(Clone)]
pub struct Found {
  pub raws: Vec<Raw>,
  pub elements: Vec<IUIAutomationElement>,
  pub slow: Slow,
}

#[derive(Clone, Copy, Default)]
pub struct Slow {
  pub controls: bool,
  pub values: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Silence {
  Gone,
  Hangs,
  NoTimeLeft,
  Stopped(Trouble),
  Failed(String),
}

#[derive(Clone)]
pub struct Asker {
  pub limits: Limits,
  pub stop: Stop,
  automation: IUIAutomation2,
  /// Without the values, for they are asked for only where there is no password.
  at_once: IUIAutomationCacheRequest,
  alone: IUIAutomationCacheRequest,
  values: IUIAutomationCacheRequest,
  has_value: IUIAutomationCondition,
  has_amount: IUIAutomationCondition,
  any: IUIAutomationCondition,
}

impl Found {
  fn above(&self, at: usize) -> impl Iterator<Item = &Raw> {
    std::iter::successors(self.raws.get(at), |raw| self.raws.get(raw.parent?))
  }

  /// Those that stand inside a control come after it, but not all next to each other.
  fn are_inside(&self, at: usize) -> Vec<bool> {
    let mut are_inside = vec![false; self.raws.len()];
    for index in at + 1..are_inside.len() {
      are_inside[index] = self.raws[index]
        .parent
        .is_some_and(|parent| parent == at || are_inside[parent]);
    }
    are_inside
  }

  fn with_all_inside(&self, at: usize) -> impl Iterator<Item = &Raw> {
    let inside = self
      .raws
      .iter()
      .zip(self.are_inside(at))
      .filter(|(_, is_inside)| *is_inside);
    std::iter::once(&self.raws[at]).chain(inside.map(|(raw, _)| raw))
  }

  /// `branch` leads from the window down to `inside`, which was read to its end.
  pub fn has_the_same(&self, branch: &Self, inside: &Self) -> bool {
    let is_it = |raw: &&Raw| branch.raws.last().is_some_and(|last| raw.is_in_place_of(last));
    let mut those = (0..self.raws.len()).filter(|at| is_it(&&self.raws[*at]));
    let (Some(at), None) = (those.next(), those.next()) else {
      return false;
    };
    // On the way down no values are read.
    let without_values = |raw: &Raw| Raw {
      parent: None,
      value: None,
      value_goes_on: false,
      is_unread: false,
      lacks_some_inside: false,
      ..raw.clone()
    };
    let up = branch.raws.iter().rev().map(without_values);
    let are_inside = self.are_inside(at);
    let there: Vec<_> = (at..self.raws.len())
      .filter(|index| *index == at || are_inside[*index])
      .collect();
    let own = |index: &usize| Raw {
      parent: self.raws[*index]
        .parent
        .and_then(|parent| there.binary_search(&parent).ok()),
      ..self.raws[*index].clone()
    };
    self.above(at).map(without_values).eq(up) && there.iter().map(own).eq(inside.raws.iter().cloned())
  }

  pub fn lacks_some(&self, at: usize) -> bool {
    self
      .with_all_inside(at)
      .any(|raw| raw.lacks_some_inside || raw.is_unread)
  }

  /// A slow app can tell less this time than it has before.
  pub fn replace_if_more_is_known(&mut self, at: usize, read_from_there: Self) {
    let known = |found: &Self, at| found.with_all_inside(at).filter(|raw| !raw.is_unread).count();
    if !read_from_there.lacks_some(0) || known(&read_from_there, 0) >= known(self, at) {
      self.replace_inside(at, read_from_there);
    }
  }

  /// What is not there although all around it was read is gone, whatever the app still says of it.
  pub fn graft(&mut self, branch: &Self) -> Option<usize> {
    let place = |raw: &Raw| self.raws.iter().position(|own| own.is_in_place_of(raw));
    let mut known = branch.raws.iter().enumerate().rev();
    let (nearest, mut at) = known.find_map(|(index, raw)| Some((index, place(raw)?)))?;
    let missing = branch.raws.iter().zip(&branch.elements).skip(nearest + 1);
    if missing.len() > 0 && !self.raws[at].lacks_some_inside {
      return None;
    }
    for (raw, element) in missing {
      self.raws.push(Raw {
        parent: Some(at),
        ..raw.clone()
      });
      self.elements.push(element.clone());
      at = self.raws.len() - 1;
    }
    Some(at)
  }

  fn replace_inside(&mut self, at: usize, read_from_there: Self) {
    let goes = self.are_inside(at);
    let mut left = 0;
    let places: Vec<_> = goes
      .iter()
      .map(|goes| {
        left += usize::from(!goes);
        left.saturating_sub(1)
      })
      .collect();
    let mut all = goes.iter();
    self.elements.retain(|_| all.next() == Some(&false));
    let mut all = goes.iter();
    self.raws.retain(|_| all.next() == Some(&false));
    for raw in &mut self.raws {
      raw.parent = raw.parent.map(|parent| places[parent]);
    }
    let place = |index: usize| if index == 0 { at } else { left + index - 1 };
    let parent = self.raws[at].parent;
    let new = read_from_there.raws.into_iter().zip(read_from_there.elements);
    for (index, (mut raw, element)) in new.enumerate() {
      raw.parent = raw.parent.map(place);
      if index == 0 {
        self.raws[at] = Raw { parent, ..raw };
        self.elements[at] = element;
      } else {
        self.raws.push(raw);
        self.elements.push(element);
      }
    }
  }
}

impl Asker {
  pub fn new(limits: Limits) -> Result<Self> {
    // SAFETY: these calls only make what is asked with later.
    unsafe {
      let automation: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
      let limit = limits.at_once.as_millis() as u32;
      automation.SetConnectionTimeout(limit)?;
      automation.SetTransactionTimeout(limit)?;
      let request = |properties: &[UIA_PROPERTY_ID], scope| -> Result<IUIAutomationCacheRequest> {
        let request = automation.CreateCacheRequest()?;
        for property in properties {
          request.AddProperty(*property)?;
        }
        request.SetTreeScope(scope)?;
        Ok(request)
      };
      let is = |property, value: bool| automation.CreatePropertyCondition(property, &VARIANT::from(value));
      let no_password = is(UIA_IsPasswordPropertyId, false)?;
      let offers = |property| automation.CreateAndCondition(&no_password, &is(property, true)?);
      Ok(Self {
        limits,
        stop: Stop::never(),
        at_once: request(&ASKED, TreeScope_Subtree)?,
        alone: request(&ASKED, TreeScope_Element)?,
        values: request(
          &[
            UIA_RuntimeIdPropertyId,
            UIA_ValueValuePropertyId,
            UIA_RangeValueValuePropertyId,
          ],
          TreeScope_Element,
        )?,
        has_value: offers(UIA_IsValuePatternAvailablePropertyId)?,
        has_amount: offers(UIA_IsRangeValuePatternAvailablePropertyId)?,
        any: automation.ControlViewCondition()?,
        automation,
      })
    }
  }

  pub fn controls(
    &self,
    window: Handle,
    only_inside: Option<IUIAutomationElement>,
    seen_together: &[Handle],
    was: Slow,
    last_question: Instant,
  ) -> std::result::Result<Found, Silence> {
    let left = last_question.saturating_duration_since(Instant::now());
    if left.is_zero() {
      return Err(Silence::NoTimeLeft);
    }
    let seen_together = [seen_together, &[window]].concat();
    let asker = Free::new((self.clone(), only_inside));
    let found = within(left + LAST_ANSWER, &self.stop, move || {
      let (asker, only_inside) = asker.take();
      // SAFETY: a window that is gone is an error like any other.
      Free::new(unsafe { asker.ask(window.into(), only_inside, &seen_together, was, last_question) })
    });
    match found.map(Free::take) {
      Some(Ok(found)) => Ok(found),
      Some(Err(_)) if !window::is_visible(window) => Err(Silence::Gone),
      Some(Err(error)) if is_late(&error) => Err(Silence::Hangs),
      Some(Err(error)) => Err(Silence::Failed(format!("{} ({})", error.message(), error.code()))),
      None => Err(self.stop.check().map_or_else(Silence::Stopped, |()| Silence::Hangs)),
    }
  }

  pub fn branch_from_the_window_down(
    &self,
    control: &IUIAutomationElement,
    windows: &[Handle],
    last_question: Instant,
  ) -> Option<(Handle, Found)> {
    let left = last_question.saturating_duration_since(Instant::now());
    let windows = windows.to_vec();
    let asker = Free::new((self.clone(), control.clone()));
    let found = within(left + LAST_ANSWER, &self.stop, move || {
      let (asker, control) = asker.take();
      Free::new(asker.walk_up(&control, &windows, last_question))
    });
    found?.take()
  }

  fn walk_up(&self, control: &IUIAutomationElement, windows: &[Handle], last: Instant) -> Option<(Handle, Found)> {
    // SAFETY: a control that is gone is an error like any other.
    let (walker, control) = unsafe {
      let walker = self.automation.ControlViewWalker().ok()?;
      (walker, control.BuildUpdatedCache(&self.alone).ok()?)
    };
    let mut elements = vec![control];
    let window = loop {
      let nearest = elements.last()?;
      let own = Handle::from(own_window(nearest));
      if windows.contains(&own) {
        break own;
      }
      if !is_in_one_of(nearest, windows) || Instant::now() >= last {
        return None;
      }
      // SAFETY: as above.
      elements.push(unsafe { walker.GetParentElementBuildCache(nearest, &self.alone) }.ok()?);
    };
    elements.reverse();
    let raws = elements.iter().zip(0usize..).map(|(element, at)| {
      let raw = self.raw(element, at.checked_sub(1));
      Raw {
        is_unread: !raw.is_password && may_have_a_value(&raw),
        lacks_some_inside: !raw.is_password,
        ..raw
      }
    });
    let raws: Vec<_> = raws.collect();
    // What a field for a password contains can be the word itself.
    let is_secret = raws.iter().rev().skip(1).any(|raw| raw.is_password);
    let slow = Slow::default();
    (!is_secret).then_some((window, Found { raws, elements, slow }))
  }

  unsafe fn ask(
    &self,
    window: HWND,
    only_inside: Option<IUIAutomationElement>,
    seen_together: &[Handle],
    was: Slow,
    last: Instant,
  ) -> Result<Found> {
    let started = Instant::now();
    // SAFETY: all of it is asked of elements that live here.
    unsafe {
      let root = |request| match &only_inside {
        Some(element) => element.BuildUpdatedCache(request),
        None => self.automation.ElementFromHandleBuildCache(window, request),
      };
      if !was.controls && started + self.limits.at_once <= last {
        // It fails if there is too much to tell at once.
        if let Ok(root) = root(&self.at_once) {
          let mut found = self.walk(root, seen_together, None, |element| inside(element.GetCachedChildren()));
          self.read_values(&mut found, was.values, last);
          return Ok(found);
        }
      }
      let began = Instant::now();
      let root = root(&self.alone)?;
      let until = last.min(began + self.limits.one_by_one);
      let is_slow = began - started >= self.limits.at_once;
      let mut found = self.walk(root, seen_together, Some(until), |element| {
        inside(element.FindAllBuildCache(TreeScope_Children, &self.any, &self.alone))
      });
      self.read_values(&mut found, true, last);
      found.slow.controls = is_slow;
      Ok(found)
    }
  }

  /// First all of one level and then the next, so that what is missing in the end is deep inside.
  fn walk<Inside: Iterator<Item = IUIAutomationElement>>(
    &self,
    root: IUIAutomationElement,
    seen_together: &[Handle],
    until: Option<Instant>,
    children: impl Fn(&IUIAutomationElement) -> Result<Inside>,
  ) -> Found {
    let mut found = Found {
      raws: vec![self.raw(&root, None)],
      elements: vec![root],
      slow: Slow::default(),
    };
    let mut at = 0;
    while at < found.elements.len() {
      if until.is_some_and(|until| Instant::now() > until) {
        for raw in &mut found.raws[at..] {
          raw.lacks_some_inside = !raw.is_password;
        }
        break;
      }
      // What a field for a password contains can be the word itself.
      if !found.raws[at].is_password {
        match children(&found.elements[at]) {
          Ok(inside) => self.add_inside(&mut found, at, inside, seen_together),
          Err(_) => found.raws[at].lacks_some_inside = true,
        }
      }
      at += 1;
    }
    found
  }

  fn add_inside(
    &self,
    found: &mut Found,
    at: usize,
    inside: impl Iterator<Item = IUIAutomationElement>,
    seen_together: &[Handle],
  ) {
    for child in inside.filter(|child| is_in_one_of(child, seen_together)) {
      let raw = self.raw(&child, Some(at));
      // The list of an open combobox of Windows contains the combobox again, and so on for ever.
      if !raw.id.is_empty() && found.above(at).any(|above| above.id == raw.id) {
        continue;
      }
      if found.elements.len() == self.limits.controls {
        found.raws[at].lacks_some_inside = true;
        break;
      }
      found.raws.push(raw);
      found.elements.push(child);
    }
  }

  fn read_values(&self, found: &mut Found, one_by_one: bool, last: Instant) {
    let began = Instant::now();
    let until = last.min(began + self.limits.one_by_one);
    let has_time = || Instant::now() < until;
    let mut told = match one_by_one {
      true => Vec::new(),
      false => values_told_soon(found, until.min(began + FEW_VALUES)),
    };
    told.resize(found.raws.len(), None);
    let is_left = |(raw, told): (&Raw, &Option<_>)| !raw.is_password && has_value(raw) && told.is_none();
    let are_left = found.raws.iter().zip(&told).any(is_left);
    let mut values: HashMap<Vec<i32>, Option<String>> = HashMap::new();
    let conditions = [(&self.has_value, true), (&self.has_amount, false)];
    for (condition, is_text) in conditions.into_iter().filter(|_| are_left) {
      let wanted = found.raws.iter().filter(|raw| match is_text {
        true => raw.has_value,
        false => raw.range.is_some(),
      });
      let mut parents: Vec<_> = wanted.map(|raw| raw.parent.unwrap_or(0)).collect();
      parents.dedup();
      let (scope, below) = match one_by_one {
        true => (TreeScope_Children, parents),
        false if parents.is_empty() => continue,
        false => (TreeScope_Subtree, vec![0]),
      };
      for parent in below.into_iter().take_while(|_| has_time()) {
        // SAFETY: the element lives in `found`. What it does not give is asked for below.
        let elements = unsafe { found.elements[parent].FindAllBuildCache(scope, condition, &self.values) };
        for element in inside(elements).into_iter().flatten() {
          let known = values.entry(self.id(&element)).or_default();
          if known.is_none() {
            *known = match is_text {
              true => text(&element, UIA_ValueValuePropertyId),
              false => amount(&element, UIA_RangeValueValuePropertyId).map(|value| round(value).to_string()),
            };
          }
        }
      }
    }
    let mut times: HashMap<&[i32], usize> = HashMap::new();
    for raw in &found.raws {
      *times.entry(&raw.id).or_default() += 1;
    }
    let is_alone: Vec<_> = found
      .raws
      .iter()
      .map(|raw| !raw.id.is_empty() && times[&*raw.id] == 1)
      .collect();
    let mut read = 0;
    let elements = found.elements.iter().zip(told);
    for ((raw, (element, told)), is_alone) in found.raws.iter_mut().zip(elements).zip(is_alone) {
      let has_value = has_value(raw);
      if raw.is_password || !may_have_a_value(raw) {
        continue;
      }
      // Windows Forms gives the same ID to a menu and to a cell of a table.
      let known = told.or_else(|| values.remove(&raw.id).filter(|_| is_alone));
      let mut ask = || {
        if !has_time() || !has_value && read == MOST_READ_AS_TEXT {
          return Err(is_not_asked());
        }
        // SAFETY: a control that is gone is an error like any other.
        raw.is_password = unsafe { element.CurrentIsPassword() }?.as_bool();
        // It has become one since it was found.
        if raw.is_password {
          return Ok(None);
        }
        if has_value {
          return value_of(element, raw.has_value);
        }
        read += 1;
        whole_text(element)
      };
      let value = known.map_or_else(&mut ask, Ok);
      let mut is_cut = false;
      let value = value.and_then(|value| match value {
        Some(value) if raw.has_value && can_be_cut_by_windows(&value) => {
          let text = if has_time() {
            text_of(element)
          } else {
            Err(is_not_asked())
          };
          match text {
            Err(error) if is_late(&error) => Err(error),
            Ok(Some(text)) => Ok(Some(text)),
            _ => {
              is_cut = true;
              Ok(Some(value))
            }
          }
        }
        value => Ok(value),
      });
      raw.is_unread = value.is_err();
      raw.value = value.unwrap_or_default();
      if let Some(value) = &mut raw.value {
        raw.value_goes_on = is_cut || value.len() >= LONGEST_VALUE;
        value.truncate(value.floor_char_boundary(LONGEST_VALUE));
      }
    }
    found.slow.values = began.elapsed() >= self.limits.one_by_one && found.raws.iter().any(|raw| raw.is_unread);
  }

  fn raw(&self, element: &IUIAutomationElement, parent: Option<usize>) -> Raw {
    let is = |property| flag(element, property) == Some(true);
    let mut offers = Vec::new();
    let mut offers_if = |is_so: bool, offer| {
      if is_so {
        offers.push(offer);
      }
    };
    let has_value = is(UIA_IsValuePatternAvailablePropertyId);
    let has_amount = is(UIA_IsRangeValuePatternAvailablePropertyId);
    let is_open = whole(element, UIA_ExpandCollapseExpandCollapseStatePropertyId);
    let opens = is(UIA_IsExpandCollapsePatternAvailablePropertyId) && is_open != Some(ExpandCollapseState_LeafNode.0);
    let ticks = is(UIA_IsTogglePatternAvailablePropertyId);
    let is_read_only = is(UIA_ValueIsReadOnlyPropertyId);
    let scrolls = |can, at| is(can).then(|| amount(element, at).unwrap_or_default().max(0.0));
    let scrolled = match is(UIA_IsScrollPatternAvailablePropertyId) {
      true => Some((
        scrolls(
          UIA_ScrollHorizontallyScrollablePropertyId,
          UIA_ScrollHorizontalScrollPercentPropertyId,
        ),
        scrolls(
          UIA_ScrollVerticallyScrollablePropertyId,
          UIA_ScrollVerticalScrollPercentPropertyId,
        ),
      )),
      false => None,
    };
    offers_if(is(UIA_IsInvokePatternAvailablePropertyId), Offer::Press);
    offers_if(ticks, Offer::Tick);
    offers_if(opens, Offer::Open);
    offers_if(is(UIA_IsSelectionItemPatternAvailablePropertyId), Offer::Choose);
    let is_set = has_value && !is_read_only || has_amount && !is(UIA_RangeValueIsReadOnlyPropertyId);
    offers_if(is_set, Offer::Set);
    offers_if(scrolled.unwrap_or_default() != (None, None), Offer::Scroll);
    let limits = || {
      let least = amount(element, UIA_RangeValueMinimumPropertyId)?;
      Some((round(least), round(amount(element, UIA_RangeValueMaximumPropertyId)?)))
    };
    // SAFETY: only what was asked for is read, and that is here already.
    unsafe {
      Raw {
        parent,
        id: self.id(element),
        kind: element.CachedControlType().unwrap_or_default().0,
        name: element.CachedName().unwrap_or_default().to_string(),
        value: None,
        value_goes_on: false,
        is_unread: false,
        lacks_some_inside: false,
        name_in_code: element.CachedAutomationId().unwrap_or_default().to_string(),
        has_own_window: !own_window(element).is_invalid(),
        place: window::area(element.CachedBoundingRectangle().unwrap_or_default()),
        offers,
        is_enabled: element.CachedIsEnabled().is_ok_and(|is| is.as_bool()),
        is_offscreen: element.CachedIsOffscreen().is_ok_and(|is| is.as_bool()),
        // If it cannot be told, it is treated like one.
        is_password: element.CachedIsPassword().map_or(true, |is| is.as_bool()),
        has_focus: element.CachedHasKeyboardFocus().is_ok_and(|is| is.as_bool()),
        has_value,
        is_read_only,
        ticked: whole(element, UIA_ToggleToggleStatePropertyId).filter(|_| ticks),
        open: is_open.filter(|_| opens),
        is_chosen: is(UIA_SelectionItemIsSelectedPropertyId),
        range: if has_amount { limits() } else { None },
        scrolled,
      }
    }
  }

  pub fn id(&self, element: &IUIAutomationElement) -> Vec<i32> {
    // SAFETY: what is given is freed after it was copied, and is as long as is said.
    unsafe {
      let Ok(list) = element.GetRuntimeId() else {
        return Vec::new();
      };
      if list.is_null() {
        return Vec::new();
      }
      let mut numbers = std::ptr::null_mut();
      let count = self
        .automation
        .IntSafeArrayToNativeArray(list, &mut numbers)
        .unwrap_or(0);
      let _ = SafeArrayDestroy(list);
      if numbers.is_null() {
        return Vec::new();
      }
      let id = std::slice::from_raw_parts(numbers, count.max(0) as usize).to_vec();
      CoTaskMemFree(Some(numbers.cast()));
      id
    }
  }

  pub fn at(&self, window: Handle) -> Option<(Vec<i32>, IUIAutomationElement)> {
    self.with_its_id(move |asker| {
      // SAFETY: a window that is gone is an error like any other.
      unsafe { asker.automation.ElementFromHandle(window.into()) }
    })
  }

  /// Also behind the end of what is kept of it. `None` if nobody can tell.
  pub fn has_in_its_value(&self, element: &IUIAutomationElement, text: &str, last_question: Instant) -> Option<bool> {
    let left = last_question.checked_duration_since(Instant::now())?;
    let (element, text) = (Free::new(element.clone()), text.to_owned());
    let found = within(left + LAST_ANSWER, &self.stop, move || {
      has_in_its_value(&element, &text).ok()
    });
    found.flatten()
  }

  pub fn focused_on_the_screen(&self) -> Option<(Vec<i32>, IUIAutomationElement)> {
    // SAFETY: an app that does not answer is an error like any other.
    self.with_its_id(|asker| unsafe { asker.automation.GetFocusedElement() })
  }

  fn with_its_id(
    &self,
    ask: impl FnOnce(&Self) -> Result<IUIAutomationElement> + Send + 'static,
  ) -> Option<(Vec<i32>, IUIAutomationElement)> {
    let asker = Free::new(self.clone());
    let found = within(self.limits.at_once, &self.stop, move || {
      let asker = asker.take();
      Free::new(ask(&asker).ok().map(|element| (asker.id(&element), element)))
    });
    found?.take().filter(|(id, _)| !id.is_empty())
  }
}

fn has_value(raw: &Raw) -> bool {
  raw.has_value || raw.range.is_some()
}

fn may_have_a_value(raw: &Raw) -> bool {
  let kind = UIA_CONTROLTYPE_ID(raw.kind);
  has_value(raw) || kind == UIA_DocumentControlTypeId || kind == UIA_EditControlTypeId
}

fn own_window(element: &IUIAutomationElement) -> HWND {
  // SAFETY: it is here already.
  unsafe { element.CachedNativeWindowHandle() }.unwrap_or_default()
}

fn is_late(error: &Error) -> bool {
  error.code().0 as u32 == UIA_E_TIMEOUT
}

fn is_not_asked() -> Error {
  HRESULT(UIA_E_TIMEOUT as i32).into()
}

/// A dialog counts as something inside the window that it belongs to, and that one can be of another app.
fn is_in_one_of(element: &IUIAutomationElement, windows: &[Handle]) -> bool {
  let own = own_window(element);
  own.is_invalid() || window::root(own.into()).is_some_and(|root| windows.contains(&root))
}

fn inside(elements: Result<IUIAutomationElementArray>) -> Result<impl Iterator<Item = IUIAutomationElement>> {
  let elements = match elements {
    // Where there is nothing, Windows can give no list and call it a success. That comes as an error that is none.
    Err(error) if error.code().is_ok() => None,
    elements => Some(elements?),
  };
  // SAFETY: it only asks, and below only as many are taken as there are.
  let count = elements.as_ref().map(|elements| unsafe { elements.Length() });
  let count = count.transpose()?.unwrap_or(0);
  Ok((0..count).filter_map(move |at| unsafe { elements.as_ref()?.GetElement(at) }.ok()))
}

/// `None` where the control has no such property, and not what is usual then.
fn property(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> Option<VARIANT> {
  // SAFETY: what was not asked for is an error like any other.
  let value = unsafe { element.GetCachedPropertyValueEx(property, true) };
  value.ok().filter(|value| !value.is_empty())
}

fn flag(element: &IUIAutomationElement, what: UIA_PROPERTY_ID) -> Option<bool> {
  bool::try_from(&property(element, what)?).ok()
}

fn whole(element: &IUIAutomationElement, what: UIA_PROPERTY_ID) -> Option<i32> {
  i32::try_from(&property(element, what)?).ok()
}

fn amount(element: &IUIAutomationElement, what: UIA_PROPERTY_ID) -> Option<f64> {
  f64::try_from(&property(element, what)?)
    .ok()
    .filter(|amount| amount.is_finite())
}

fn values_told_soon(found: &mut Found, until: Instant) -> Vec<Option<Option<String>>> {
  let mut told = Vec::new();
  for (raw, element) in found.raws.iter_mut().zip(&found.elements) {
    if Instant::now() >= until {
      break;
    }
    if raw.is_password || !has_value(raw) {
      told.push(None);
      continue;
    }
    // SAFETY: a control that is gone is an error like any other.
    let is_password = unsafe { element.CurrentIsPassword() };
    // It has become one since it was found.
    raw.is_password = is_password.as_ref().is_ok_and(|is| is.as_bool());
    let may_be_asked = is_password.is_ok() && !raw.is_password;
    told.push(may_be_asked.then(|| value_of(element, raw.has_value).ok()).flatten());
  }
  told
}

fn text(element: &IUIAutomationElement, what: UIA_PROPERTY_ID) -> Option<String> {
  let text = BSTR::try_from(&property(element, what)?).ok()?;
  Some(String::from_utf16_lossy(&text))
}

fn value_of(element: &IUIAutomationElement, is_text: bool) -> Result<Option<String>> {
  let what = if is_text {
    UIA_ValueValuePropertyId
  } else {
    UIA_RangeValueValuePropertyId
  };
  // SAFETY: a control that is gone is an error like any other.
  let value = unsafe { element.GetCurrentPropertyValueEx(what, true) }?;
  Ok(match is_text {
    true => BSTR::try_from(&value).ok().map(|text| String::from_utf16_lossy(&text)),
    false => f64::try_from(&value).ok().map(|amount| round(amount).to_string()),
  })
}

fn can_be_cut_by_windows(value: &str) -> bool {
  CUT_BY_WINDOWS.contains(&value.encode_utf16().count())
}

/// `None` as well if it holds a password by now.
fn text_of(element: &IUIAutomationElement) -> Result<Option<String>> {
  // SAFETY: a control that is gone is an error like any other.
  match unsafe { element.CurrentIsPassword() }?.as_bool() {
    true => Ok(None),
    false => whole_text(element),
  }
}

fn has_in_its_value(element: &IUIAutomationElement, text: &str) -> Result<bool> {
  // SAFETY: a control that is gone is an error like any other.
  if unsafe { element.CurrentIsPassword() }?.as_bool() {
    return Err(is_not_asked());
  }
  if let Some(value) = value_of(element, true)? {
    let has_it = has(&value, text);
    if has_it || !can_be_cut_by_windows(&value) {
      return Ok(has_it);
    }
  }
  // SAFETY: a control that has no such text is an error like any other.
  let found = unsafe {
    let pattern: IUIAutomationTextPattern = element.GetCurrentPatternAs(UIA_TextPatternId)?;
    pattern.DocumentRange()?.FindText(&BSTR::from(text), false, true)
  };
  match found {
    Err(error) if error.code().is_ok() => Ok(false),
    found => found.map(|_| true),
  }
}

fn round(amount: f64) -> f64 {
  (amount * 100.0).round() / 100.0
}

fn whole_text(element: &IUIAutomationElement) -> Result<Option<String>> {
  // SAFETY: a control that has no such text is an error like any other.
  let text = unsafe {
    let pattern = element.GetCurrentPattern(UIA_TextPatternId);
    pattern
      .and_then(|pattern| pattern.cast::<IUIAutomationTextPattern>())
      .and_then(|pattern| pattern.DocumentRange()?.GetText(LONGEST_VALUE as i32))
  };
  match text {
    Err(error) if error.code().is_ok() => Ok(None),
    text => text.map(|text| Some(String::from_utf16_lossy(&text))),
  }
}
