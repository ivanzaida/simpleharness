#![allow(non_upper_case_globals, reason = "they have the names that Windows gives them")]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::{Found, LONGEST_VALUE, Limits, Silence, Slow, round};
use crate::hands::look::kinds::*;
use crate::hands::look::tree::Raw;
use crate::hands::mac::ax::{self, Answer, Fault, Value};
use crate::hands::mac::{access, known, server};
use crate::hands::window::front_process;
use crate::hands::{Area, Handle, Offer, Point, Stop, has, window};

pub use crate::hands::mac::ax::Element;

/// The menus of an app hardly change, and to ask for all of them takes as long as for a whole window.
const MENUS_STAY: Duration = Duration::from_secs(3);
const DEEPEST_MENU: usize = 4;
const MOST_IN_MENUS: usize = 1500;
const LONGEST_ROW: usize = 200;
/// A sheet or a menu stands in its own window, and the two are not told to the same point.
const NEARLY: i32 = 12;

const ASKED: [&str; 25] = [
  "AXRole",
  "AXSubrole",
  "AXTitle",
  "AXDescription",
  "AXPosition",
  "AXSize",
  "AXEnabled",
  "AXFocused",
  "AXSelected",
  "AXIdentifier",
  "AXChildren",
  "AXVisibleRows",
  "AXVisibleChildren",
  "AXHeader",
  "AXTitleUIElement",
  "AXPlaceholderValue",
  "AXHelp",
  "AXMinValue",
  "AXMaxValue",
  "AXDisclosing",
  "AXExpanded",
  "AXVerticalScrollBar",
  "AXHorizontalScrollBar",
  "AXNumberOfCharacters",
  "AXRoleDescription",
];

struct Said(HashMap<&'static str, Value>);

impl Said {
  fn by(element: &Element) -> Answer<Self> {
    let values = element.get_all(&ASKED)?;
    let said = ASKED.into_iter().zip(values);
    Ok(Self(said.filter_map(|(name, value)| Some((name, value?))).collect()))
  }

  fn text(&self, name: &str) -> Option<String> {
    let text = self.0.get(name)?.text()?;
    (!text.trim().is_empty()).then_some(text)
  }

  fn flag(&self, name: &str) -> Option<bool> {
    self.0.get(name)?.flag()
  }

  fn number(&self, name: &str) -> Option<f64> {
    self.0.get(name)?.number().filter(|number| number.is_finite())
  }

  fn element(&self, name: &str) -> Option<Element> {
    self.0.get(name)?.element()
  }

  fn elements(&self, name: &str) -> Vec<Element> {
    self.0.get(name).map(Value::elements).unwrap_or_default()
  }

  fn place(&self) -> Option<Area> {
    ax::area(self.0.get("AXPosition"), self.0.get("AXSize"))
  }
}

type Menus = (Instant, Vec<(Raw, Element)>);

#[derive(Clone)]
pub struct Asker {
  pub limits: Limits,
  pub stop: Stop,
  /// What is drawn in a window of its own stands inside another one for its app, and only from there it can be found.
  popups: Arc<Mutex<HashMap<Handle, Element>>>,
  menus: Arc<Mutex<HashMap<u32, Menus>>>,
}

/// What the children of an element have to know of it.
#[derive(Clone)]
struct Around {
  at: usize,
  role: String,
  row: Option<usize>,
}

struct Walk<'a> {
  asker: &'a Asker,
  window: Handle,
  popups: Vec<(Handle, Area)>,
  until: Instant,
  found: Found,
  /// The first ones are asked first, so that what is missing in the end is deep inside.
  waiting: std::collections::VecDeque<(Element, Around)>,
  title: String,
  title_bar: Option<usize>,
  texts_of_rows: HashMap<usize, String>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Asker {
  pub fn new(limits: Limits) -> Result<Self, String> {
    if let Some(why) = access::missing() {
      return Err(why);
    }
    Ok(Self {
      limits,
      stop: Stop::never(),
      popups: Arc::default(),
      menus: Arc::default(),
    })
  }

  pub fn controls(
    &self,
    window: Handle,
    only_inside: Option<Element>,
    seen_together: &[Handle],
    _: Slow,
    last_question: Instant,
  ) -> Result<Found, Silence> {
    let began = Instant::now();
    if began >= last_question {
      return Err(Silence::NoTimeLeft);
    }
    let is_inside = only_inside.is_some();
    let Some(root) = only_inside.or_else(|| self.root_of(window)) else {
      return match server::one(window) {
        Some(about) => Ok(silent(&about)),
        None => Err(Silence::Gone),
      };
    };
    let mut walk = Walk::new(
      self,
      window,
      seen_together,
      last_question.min(began + self.limits.at_once),
    );
    walk.goes_through(root.clone())?;
    if !is_inside && self.has_the_menus(&root) {
      walk.adds_the_menus(root.process());
    }
    walk.found.slow.controls = began.elapsed() >= self.limits.at_once;
    Ok(walk.found)
  }

  fn root_of(&self, window: Handle) -> Option<Element> {
    if let Some(element) = known::element(window) {
      return Some(element);
    }
    let mut popups = lock(&self.popups);
    popups.retain(|popup, _| window::exists(*popup));
    if let Some(known) = popups.get(&window).filter(|known| known.get("AXRole").is_ok()) {
      return Some(known.clone());
    }
    drop(popups);
    let about = server::one(window)?;
    let middle = Point {
      x: about.place.x + about.place.width / 2,
      y: about.place.y + about.place.height / 2,
    };
    let there = ax::app(about.process)?.at(middle)?;
    let same = there
      .with_all_around()
      .filter(|around| around.area().is_some_and(|area| is_near(area, about.place)));
    let outermost = same.last().filter(|found| found.role() != "AXWindow")?;
    lock(&self.popups).insert(window, outermost.clone());
    Some(outermost)
  }

  /// They work on one window of the app, whichever of its windows is looked at.
  fn has_the_menus(&self, window: &Element) -> bool {
    let Some(app) = ax::app(window.process()) else {
      return false;
    };
    let main = app.element("AXMainWindow").or_else(|| app.element("AXFocusedWindow"));
    match main {
      Some(main) => main == *window,
      None => window.role() == "AXWindow",
    }
  }

  pub fn branch_from_the_window_down(
    &self,
    control: &Element,
    windows: &[Handle],
    last_question: Instant,
  ) -> Option<(Handle, Found)> {
    let mut elements = Vec::new();
    let mut window = None;
    for element in control.with_all_around() {
      if Instant::now() >= last_question {
        return None;
      }
      let is_a_popup = |popup: &Handle| lock(&self.popups).get(popup) == Some(&element);
      let own = element
        .window()
        .filter(|own| windows.contains(own) && known::element(*own).as_ref() == Some(&element));
      window = own.or_else(|| windows.iter().copied().find(is_a_popup));
      elements.push(element);
      if window.is_some() {
        break;
      }
    }
    let window = window?;
    elements.reverse();
    let mut raws: Vec<Raw> = Vec::new();
    let mut role = String::new();
    for (at, element) in elements.iter().enumerate() {
      let said = Said::by(element).ok()?;
      let mut raw = raw(element, &said, at.checked_sub(1), &role);
      // What a field for a password contains can be the word itself.
      if raws.last().is_some_and(|around| around.is_password) {
        return None;
      }
      raw.lacks_some_inside = !raw.is_password;
      raw.is_unread = !raw.is_password && has_its_value_read(&raw);
      role = said.text("AXRole").unwrap_or_default();
      raws.push(raw);
    }
    let slow = Slow::default();
    Some((window, Found { raws, elements, slow }))
  }

  pub fn id(&self, element: &Element) -> Vec<i32> {
    element.id()
  }

  pub fn at(&self, window: Handle) -> Option<(Vec<i32>, Element)> {
    let element = self.root_of(window)?;
    Some((self.id(&element), element))
  }

  /// Also behind the end of what is kept of it. `None` if nobody can tell.
  pub fn has_in_its_value(&self, element: &Element, text: &str, last_question: Instant) -> Option<bool> {
    if Instant::now() >= last_question || is_password(element)? {
      return None;
    }
    Some(has(&element.text("AXValue")?, text))
  }

  pub fn focused_on_the_screen(&self) -> Option<(Vec<i32>, Element)> {
    let element = ax::app(front_process()?)?.element("AXFocusedUIElement")?;
    Some((self.id(&element), element))
  }
}

/// `None` if it does not say.
pub fn is_password(element: &Element) -> Option<bool> {
  match element.get("AXSubrole") {
    Ok(subrole) => Some(subrole.text().as_deref() == Some(PASSWORD)),
    Err(Fault::HasNone | Fault::Other(_)) => Some(false),
    Err(_) => None,
  }
}

const PASSWORD: &str = "AXSecureTextField";

fn silent(window: &server::Listed) -> Found {
  let raw = Raw {
    kind: UIA_WindowControlTypeId.0,
    name: window.title.clone(),
    place: window.place,
    is_enabled: true,
    ..Raw::default()
  };
  Found {
    raws: vec![raw],
    elements: ax::app(window.process).into_iter().collect(),
    slow: Slow::default(),
  }
}

fn is_near(one: Area, other: Area) -> bool {
  let near = |one: i32, other: i32| (one - other).abs() <= NEARLY;
  near(one.x, other.x)
    && near(one.y, other.y)
    && near(one.x + one.width, other.x + other.width)
    && near(one.y + one.height, other.y + other.height)
}

impl<'a> Walk<'a> {
  fn new(asker: &'a Asker, window: Handle, seen_together: &[Handle], until: Instant) -> Self {
    let others = seen_together.iter().filter(|other| **other != window);
    let popups = others.filter_map(|popup| Some((*popup, server::one(*popup)?.place)));
    Self {
      asker,
      window,
      popups: popups.collect(),
      until,
      found: Found {
        raws: Vec::new(),
        elements: Vec::new(),
        slow: Slow::default(),
      },
      waiting: Default::default(),
      title: String::new(),
      title_bar: None,
      texts_of_rows: HashMap::new(),
    }
  }

  fn goes_through(&mut self, root: Element) -> Result<(), Silence> {
    let said = Said::by(&root).map_err(|fault| match fault {
      _ if !window::is_visible(self.window) => Silence::Gone,
      Fault::Gone => Silence::Gone,
      Fault::Late => Silence::Hangs,
      other => Silence::Failed(other.to_string()),
    })?;
    self.title = said.text("AXTitle").unwrap_or_default();
    let raw = raw(&root, &said, None, "");
    let row = is_a_row(&raw).then_some(0);
    self.adds(root, raw, said, row);
    while let Some((element, around)) = self.waiting.pop_front() {
      let is_too_much = self.found.raws.len() >= self.asker.limits.controls;
      if is_too_much || Instant::now() >= self.until {
        self.found.raws[around.at].lacks_some_inside = true;
        continue;
      }
      self.asker.stop.check().map_err(Silence::Stopped)?;
      match Said::by(&element) {
        Ok(said) => self.goes_into(element, said, &around),
        Err(Fault::Late) => return Err(Silence::Hangs),
        // It has gone meanwhile.
        Err(_) => {}
      }
    }
    self.names_the_rows();
    Ok(())
  }

  fn goes_into(&mut self, element: Element, said: Said, around: &Around) {
    let role = said.text("AXRole").unwrap_or_default();
    if self.is_drawn_elsewhere(&element, &role, &said) || is_left_out(&role, &said) {
      return;
    }
    if role == "AXDisclosureTriangle"
      && let Some(row) = around.row
    {
      let is_open = self.found.raws[row]
        .open
        .is_some_and(|open| open == ExpandCollapseState_Expanded.0);
      let row = &mut self.found.raws[row];
      row.open = Some(if is_open {
        ExpandCollapseState_Expanded.0
      } else {
        ExpandCollapseState_Collapsed.0
      });
      row.offers.push(Offer::Open);
      return;
    }
    let mut raw = raw(&element, &said, Some(around.at), &around.role);
    let is_twice = std::iter::successors(Some(around.at), |at| self.found.raws[*at].parent)
      .any(|above| !raw.id.is_empty() && self.found.raws[above].id == raw.id);
    if is_twice {
      return;
    }
    if around.at == 0 && self.is_of_the_title_bar(&said, &raw) {
      raw.parent = Some(self.title_bar(&element));
    }
    let at = self.found.raws.len();
    let row = if is_a_row(&raw) { Some(at) } else { around.row };
    if raw.is_a_text_of_a_row()
      && let Some(row) = around.row
    {
      let text = self.texts_of_rows.entry(row).or_default();
      let more = raw
        .value
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or(&raw.name);
      if text.len() < LONGEST_ROW && !more.is_empty() {
        *text += if text.is_empty() { "" } else { " " };
        *text += more;
      }
    }
    self.adds(element, raw, said, row);
  }

  fn adds(&mut self, element: Element, mut raw: Raw, said: Said, row: Option<usize>) {
    let role = said.text("AXRole").unwrap_or_default();
    let mut inside = match raw.is_password {
      true => Vec::new(),
      false => inside(&role, &said),
    };
    let bars = ["AXVerticalScrollBar", "AXHorizontalScrollBar"].map(|bar| said.element(bar));
    if raw.kind == UIA_PaneControlTypeId.0 && role == "AXScrollArea" {
      let [down, right] = bars.each_ref().map(|bar| scrolled(bar.as_ref()));
      raw.scrolled = Some((right, down));
      if (right, down) != (None, None) {
        raw.offers.push(Offer::Scroll);
      }
      inside.retain(|child| !bars.iter().flatten().any(|bar| bar == child));
    }
    let sheet = inside
      .iter()
      .find(|child| role == "AXWindow" && !self.popups.is_empty() && child.role() == "AXSheet");
    if let Some(sheet) = sheet.cloned() {
      // The window takes nothing until that is answered.
      inside = vec![sheet];
    }
    let at = self.found.raws.len();
    self.found.raws.push(raw);
    self.found.elements.push(element);
    let around = Around { at, role, row };
    self
      .waiting
      .extend(inside.into_iter().map(|child| (child, around.clone())));
  }

  /// A part of the tree that has a window of its own is read together with that.
  fn is_drawn_elsewhere(&self, element: &Element, role: &str, said: &Said) -> bool {
    let can_be = ["AXMenu", "AXSheet", "AXPopover", "AXWindow", "AXList", "AXHelpTag"].contains(&role);
    let Some(place) = said.place().filter(|_| can_be) else {
      return false;
    };
    let Some((popup, _)) = self.popups.iter().find(|(_, popup)| is_near(place, *popup)) else {
      return false;
    };
    lock(&self.asker.popups).insert(*popup, element.clone());
    true
  }

  fn is_of_the_title_bar(&self, said: &Said, raw: &Raw) -> bool {
    let subrole = said.text("AXSubrole").unwrap_or_default();
    let is_its_text = raw.kind == UIA_TextControlTypeId.0 && !self.title.is_empty() && raw.name == self.title;
    is_its_text || WINDOW_BUTTONS.iter().any(|(known, _)| *known == subrole)
  }

  /// Every window has these, so an app that tells no more than this tells nothing.
  fn title_bar(&mut self, near: &Element) -> usize {
    if let Some(known) = self.title_bar {
      return known;
    }
    let mut id = self.found.raws[0].id.clone();
    id.push(1);
    let raw = Raw {
      parent: Some(0),
      id,
      kind: UIA_TitleBarControlTypeId.0,
      place: self.found.raws[0].place,
      is_enabled: true,
      ..Raw::default()
    };
    self.found.raws.push(raw);
    self.found.elements.push(near.clone());
    *self.title_bar.insert(self.found.raws.len() - 1)
  }

  fn names_the_rows(&mut self) {
    for (row, text) in self.texts_of_rows.drain() {
      let raw = &mut self.found.raws[row];
      let is_named_so = [UIA_ListItemControlTypeId.0, UIA_TreeItemControlTypeId.0].contains(&raw.kind);
      if is_named_so && raw.name.is_empty() {
        raw.name = text;
      }
    }
  }

  fn adds_the_menus(&mut self, process: u32) {
    let known = lock(&self.asker.menus).get(&process).cloned();
    let known = known.filter(|(asked, _)| asked.elapsed() < MENUS_STAY);
    let (menus, is_whole) = match known {
      Some((_, menus)) => (menus, true),
      None => {
        let (menus, is_whole) = menus_of(process, self.until);
        if is_whole {
          lock(&self.asker.menus).insert(process, (Instant::now(), menus.clone()));
        }
        (menus, is_whole)
      }
    };
    let first = self.found.raws.len();
    self.found.raws[0].lacks_some_inside |= !is_whole;
    for (mut raw, element) in menus {
      raw.parent = Some(raw.parent.map_or(0, |parent| parent + first));
      self.found.raws.push(raw);
      self.found.elements.push(element);
    }
  }
}

impl Raw {
  fn is_a_text_of_a_row(&self) -> bool {
    self.kind == UIA_TextControlTypeId.0 || self.kind == UIA_EditControlTypeId.0 && !self.is_password
  }
}

/// All that they hold, for an item can be pressed without opening the menu that it is in.
fn menus_of(process: u32, until: Instant) -> (Vec<(Raw, Element)>, bool) {
  const ASKED: [&str; 9] = [
    "AXRole",
    "AXTitle",
    "AXEnabled",
    "AXChildren",
    "AXPosition",
    "AXSize",
    "AXMenuItemMarkChar",
    "AXMenuItemCmdChar",
    "AXMenuItemCmdModifiers",
  ];
  let Some(bar) = ax::app(process).and_then(|app| app.element("AXMenuBar")) else {
    return (Vec::new(), true);
  };
  let menu_bar = Raw {
    id: bar.id(),
    kind: UIA_MenuBarControlTypeId.0,
    is_enabled: true,
    is_of_the_menu_bar: true,
    ..Raw::default()
  };
  // The first one is the same in each app: about the Mac itself, and how to turn it off.
  let tops = bar.elements("AXChildren").into_iter().skip(1);
  let mut waiting: std::collections::VecDeque<_> = tops.map(|top| (top, 0, 0)).collect();
  let mut found = vec![(menu_bar, bar)];
  let mut is_whole = true;
  while let Some((element, parent, depth)) = waiting.pop_front() {
    if found.len() >= MOST_IN_MENUS || Instant::now() >= until {
      is_whole = false;
      break;
    }
    let Ok(said) = element.get_all(&ASKED) else { continue };
    let text = |at: usize| {
      said[at]
        .as_ref()
        .and_then(Value::text)
        .filter(|text| !text.trim().is_empty())
    };
    let children = said[3].as_ref().map(Value::elements).unwrap_or_default();
    if text(0).as_deref() == Some("AXMenu") {
      waiting.extend(children.into_iter().map(|child| (child, parent, depth)));
      continue;
    }
    // A line between two groups has no name.
    let Some(name) = text(1) else { continue };
    let holds_more = !children.is_empty();
    let key = shortcut(text(7).as_deref(), said[8].as_ref().and_then(Value::number));
    found.push((
      Raw {
        parent: Some(parent),
        id: element.id(),
        kind: UIA_MenuItemControlTypeId.0,
        name: key.map_or_else(|| name.clone(), |key| format!("{name} ({key})")),
        is_enabled: said[2].as_ref().and_then(Value::flag) != Some(false),
        is_of_the_menu_bar: true,
        is_chosen: text(6).is_some(),
        offers: if holds_more { Vec::new() } else { vec![Offer::Press] },
        ..Raw::default()
      },
      element,
    ));
    let at = found.len() - 1;
    if depth < DEEPEST_MENU {
      waiting.extend(children.into_iter().map(|child| (child, at, depth + 1)));
    }
  }
  (found, is_whole)
}

/// As `key` takes it. The bits say what else is held, and one of them that cmd is not.
fn shortcut(sign: Option<&str>, held: Option<f64>) -> Option<String> {
  const FN: u32 = 16;
  let sign = sign?.trim().to_lowercase();
  let held = held.unwrap_or_default() as u32;
  if held & FN != 0 {
    return None;
  }
  let names = [(4, "ctrl"), (2, "alt"), (1, "shift")];
  let names = names.iter().filter(|(bit, _)| held & bit != 0).map(|(_, name)| *name);
  let names = names.chain((held & 8 == 0).then_some("cmd"));
  let is_seen = !sign.is_empty() && !sign.chars().any(|sign| sign.is_control() || !sign.is_ascii());
  is_seen.then(|| names.chain([&*sign]).collect::<Vec<_>>().join("+"))
}

const WINDOW_BUTTONS: [(&str, &str); 4] = [
  ("AXCloseButton", "Close"),
  ("AXMinimizeButton", "Minimize"),
  ("AXZoomButton", "Zoom"),
  ("AXFullScreenButton", "Full screen"),
];
/// These have a picture and no words.
const OTHER_BUTTONS: [(&str, &str); 6] = [
  ("AXIncrementArrow", "More"),
  ("AXDecrementArrow", "Less"),
  ("AXIncrementPage", "A page on"),
  ("AXDecrementPage", "A page back"),
  ("AXSearchField", "Search"),
  ("AXToolbarButton", "Toolbar"),
];

fn is_a_row(raw: &Raw) -> bool {
  [
    UIA_ListItemControlTypeId.0,
    UIA_TreeItemControlTypeId.0,
    UIA_DataItemControlTypeId.0,
  ]
  .contains(&raw.kind)
}

/// A menu that nobody has opened is there all the same, without a size.
fn is_left_out(role: &str, said: &Said) -> bool {
  let is_nowhere = said.place().is_none_or(|place| place.width <= 0 || place.height <= 0);
  ["AXColumn", "AXGrowArea", "AXMatte", "AXRuler"].contains(&role) || role == "AXMenu" && is_nowhere
}

fn inside(role: &str, said: &Said) -> Vec<Element> {
  let mut all = said.elements("AXChildren");
  let seen = match role {
    // A long list has all its rows, also those that nobody sees.
    "AXTable" | "AXOutline" => said.elements("AXVisibleRows"),
    "AXList" | "AXGrid" => said.elements("AXVisibleChildren"),
    _ => Vec::new(),
  };
  if !seen.is_empty() {
    all = said.element("AXHeader").into_iter().chain(seen).collect();
  }
  all
}

/// In percent. `None` if it does not scroll that way, for then the bar is switched off.
fn scrolled(bar: Option<&Element>) -> Option<f64> {
  let said = bar?.get_all(&["AXValue", "AXEnabled"]).ok()?;
  let is_on = said[1].as_ref().and_then(Value::flag) != Some(false);
  let at = said[0].as_ref()?.number().filter(|at| is_on && at.is_finite())?;
  Some(round(at.clamp(0.0, 1.0) * 100.0))
}

fn kind_of(role: &str, subrole: &str, around: &str) -> UIA_CONTROLTYPE_ID {
  match (role, subrole) {
    ("AXRadioButton", "AXTabButton") => UIA_TabItemControlTypeId,
    ("AXRadioButton", _) if around == "AXTabGroup" => UIA_TabItemControlTypeId,
    ("AXCheckBox", "AXToggle") => UIA_ButtonControlTypeId,
    ("AXButton" | "AXMenuButton" | "AXColorWell" | "AXDisclosureTriangle" | "AXDockItem", _) => UIA_ButtonControlTypeId,
    ("AXCheckBox" | "AXSwitch", _) => UIA_CheckBoxControlTypeId,
    ("AXRadioButton", _) => UIA_RadioButtonControlTypeId,
    ("AXPopUpButton" | "AXComboBox", _) => UIA_ComboBoxControlTypeId,
    ("AXTextField" | "AXTextArea" | "AXDateTimeArea" | "AXDateField" | "AXTimeField", _) => UIA_EditControlTypeId,
    ("AXStaticText" | "AXHeading", _) => UIA_TextControlTypeId,
    ("AXLink", _) => UIA_HyperlinkControlTypeId,
    ("AXImage", _) => UIA_ImageControlTypeId,
    ("AXTable", _) => UIA_DataGridControlTypeId,
    ("AXOutline", _) => UIA_TreeControlTypeId,
    // What SwiftUI draws as it is scrolled there.
    ("AXList" | "AXGrid", _) | ("AXOpaqueProviderGroup", "AXOpaqueProviderGrid" | "AXOpaqueProviderList") => {
      UIA_ListControlTypeId
    }
    ("AXRow", _) => match around {
      "AXOutline" => UIA_TreeItemControlTypeId,
      "AXList" => UIA_ListItemControlTypeId,
      _ => UIA_DataItemControlTypeId,
    },
    ("AXTabGroup", _) => UIA_TabControlTypeId,
    ("AXToolbar", _) => UIA_ToolBarControlTypeId,
    ("AXGroup" | "AXRadioGroup", _) => UIA_GroupControlTypeId,
    ("AXScrollArea" | "AXSplitGroup" | "AXBrowser" | "AXLayoutArea" | "AXDrawer" | "AXPopover", _) => {
      UIA_PaneControlTypeId
    }
    ("AXSplitter", _) => UIA_SeparatorControlTypeId,
    ("AXWebArea", _) => UIA_DocumentControlTypeId,
    ("AXWindow" | "AXSheet", _) => UIA_WindowControlTypeId,
    ("AXMenu", _) => UIA_MenuControlTypeId,
    ("AXMenuBar", _) => UIA_MenuBarControlTypeId,
    ("AXMenuItem" | "AXMenuBarItem", _) => UIA_MenuItemControlTypeId,
    ("AXProgressIndicator" | "AXBusyIndicator" | "AXLevelIndicator" | "AXRelevanceIndicator", _) => {
      UIA_ProgressBarControlTypeId
    }
    ("AXSlider", _) => UIA_SliderControlTypeId,
    ("AXIncrementor", _) => UIA_SpinnerControlTypeId,
    ("AXScrollBar", _) => UIA_ScrollBarControlTypeId,
    ("AXValueIndicator" | "AXHandle", _) => UIA_ThumbControlTypeId,
    ("AXHelpTag", _) => UIA_ToolTipControlTypeId,
    _ => UIA_CustomControlTypeId,
  }
}

const WITH_A_VALUE: [UIA_CONTROLTYPE_ID; 5] = [
  UIA_EditControlTypeId,
  UIA_ComboBoxControlTypeId,
  UIA_SliderControlTypeId,
  UIA_SpinnerControlTypeId,
  UIA_ProgressBarControlTypeId,
];

fn has_its_value_read(raw: &Raw) -> bool {
  WITH_A_VALUE.contains(&UIA_CONTROLTYPE_ID(raw.kind))
}

fn raw(element: &Element, said: &Said, parent: Option<usize>, around: &str) -> Raw {
  let role = said.text("AXRole").unwrap_or_default();
  let subrole = said.text("AXSubrole").unwrap_or_default();
  let kind = kind_of(&role, &subrole, around);
  let mut raw = Raw {
    parent,
    id: element.id(),
    kind: kind.0,
    name: name(&role, &subrole, said),
    name_in_code: said
      .text("AXIdentifier")
      .filter(|name| !name.starts_with("_NS:"))
      .unwrap_or_default(),
    place: said.place().unwrap_or_default(),
    is_enabled: said.flag("AXEnabled") != Some(false),
    is_password: subrole == PASSWORD,
    has_focus: said.flag("AXFocused") == Some(true),
    ..Raw::default()
  };
  offers(element, &role, kind, said, &mut raw);
  read_the_value(element, &role, kind, said, &mut raw);
  raw
}

fn name(role: &str, subrole: &str, said: &Said) -> String {
  let known = |names: &[(&str, &str)]| {
    names
      .iter()
      .find(|(known, _)| *known == subrole)
      .map(|(_, name)| (*name).into())
  };
  let title = || {
    said
      .element("AXTitleUIElement")
      .and_then(|title| title.text("AXValue").or_else(|| title.text("AXTitle")))
  };
  let is_a_field = ["AXTextField", "AXTextArea", "AXComboBox"].contains(&role);
  let hint = || said.text("AXPlaceholderValue").filter(|_| is_a_field);
  // What only says what kind of thing it is, is of use where there is nothing else.
  let help = || {
    said
      .text("AXHelp")
      .filter(|_| role != "AXGroup" && role != "AXStaticText")
  };
  known(&WINDOW_BUTTONS)
    .or_else(|| said.text("AXTitle"))
    .or_else(|| said.text("AXDescription"))
    .or_else(title)
    .or_else(hint)
    .or_else(help)
    .or_else(|| known(&OTHER_BUTTONS))
    .unwrap_or_default()
}

fn offers(element: &Element, role: &str, kind: UIA_CONTROLTYPE_ID, said: &Said, raw: &mut Raw) {
  let can_be_pressed = || element.actions().iter().any(|action| action == "AXPress");
  match kind {
    UIA_ButtonControlTypeId if role == "AXCheckBox" => raw.offers.push(Offer::Tick),
    UIA_ButtonControlTypeId | UIA_HyperlinkControlTypeId => raw.offers.push(Offer::Press),
    UIA_CheckBoxControlTypeId => raw.offers.push(Offer::Tick),
    UIA_RadioButtonControlTypeId | UIA_TabItemControlTypeId => raw.offers.push(Offer::Choose),
    UIA_ComboBoxControlTypeId => raw.offers.push(Offer::Open),
    UIA_MenuItemControlTypeId => raw.offers.push(Offer::Press),
    UIA_ListItemControlTypeId | UIA_TreeItemControlTypeId | UIA_DataItemControlTypeId => {
      raw.is_chosen = said.flag("AXSelected") == Some(true);
      raw.offers.push(Offer::Choose);
    }
    // Most of these only hold others, and each question costs as much as all else about them.
    UIA_ImageControlTypeId | UIA_CustomControlTypeId if can_be_pressed() => raw.offers.push(Offer::Press),
    UIA_GroupControlTypeId if !raw.name.is_empty() && can_be_pressed() => raw.offers.push(Offer::Press),
    _ => {}
  }
  let is_open = said.flag("AXExpanded").or_else(|| said.flag("AXDisclosing"));
  if let Some(is_open) = is_open.filter(|is_open| *is_open || raw.offers.contains(&Offer::Open)) {
    raw.open = Some(match is_open {
      true => ExpandCollapseState_Expanded.0,
      false => ExpandCollapseState_Collapsed.0,
    });
  }
}

fn read_the_value(element: &Element, role: &str, kind: UIA_CONTROLTYPE_ID, said: &Said, raw: &mut Raw) {
  if raw.is_password {
    raw.has_value = true;
    return;
  }
  let is_ticked = role == "AXCheckBox" || role == "AXSwitch";
  let is_asked = is_ticked
    || WITH_A_VALUE.contains(&kind)
    || [
      UIA_TextControlTypeId,
      UIA_RadioButtonControlTypeId,
      UIA_TabItemControlTypeId,
    ]
    .contains(&kind);
  if !is_asked {
    return;
  }
  let mut is_a_date = false;
  let length = said.number("AXNumberOfCharacters").unwrap_or_default() as usize;
  if length > LONGEST_VALUE && kind == UIA_EditControlTypeId {
    raw.value = element.text_in((0, LONGEST_VALUE));
    raw.value_goes_on = raw.value.is_some();
    raw.is_unread = raw.value.is_none();
  } else {
    let value = match element.get("AXValue") {
      Ok(value) => Some(value),
      Err(Fault::Late) => {
        raw.is_unread = true;
        None
      }
      Err(_) => None,
    };
    is_a_date = value.as_ref().is_some_and(Value::is_a_date);
    take_the_value(value.as_ref(), is_ticked, kind, raw);
  }
  if let Some(value) = &mut raw.value {
    raw.value_goes_on |= value.len() >= LONGEST_VALUE;
    value.truncate(value.floor_char_boundary(LONGEST_VALUE));
  }
  if WITH_A_VALUE.contains(&kind) && kind != UIA_ProgressBarControlTypeId {
    raw.has_value = true;
    let is_a_menu = role == "AXPopUpButton";
    let can_be_set = is_a_menu || raw.is_enabled && element.can_set("AXValue");
    raw.is_read_only = !can_be_set;
    // It says that it can be set, and then takes no text.
    if can_be_set && !is_a_date {
      raw.offers.push(Offer::Set);
    }
    if [UIA_SliderControlTypeId, UIA_SpinnerControlTypeId].contains(&kind) {
      let limits = (said.number("AXMinValue"), said.number("AXMaxValue"));
      raw.range = match limits {
        (Some(least), Some(most)) => Some((round(least), round(most))),
        _ => None,
      };
    }
  }
}

fn take_the_value(value: Option<&Value>, is_ticked: bool, kind: UIA_CONTROLTYPE_ID, raw: &mut Raw) {
  let number = value.and_then(Value::number);
  let text = value.and_then(Value::text);
  match kind {
    _ if is_ticked => {
      raw.ticked = number.map(|number| match number as i32 {
        0 => ToggleState_Off.0,
        1 => ToggleState_On.0,
        _ => ToggleState_Indeterminate.0,
      });
    }
    UIA_RadioButtonControlTypeId | UIA_TabItemControlTypeId => raw.is_chosen = number == Some(1.0),
    UIA_TextControlTypeId => {
      let text = text.or_else(|| Some(round(number?).to_string())).unwrap_or_default();
      if !text.trim().is_empty() {
        raw.name = text;
      }
    }
    _ => raw.value = text.or_else(|| Some(round(number?).to_string())),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn look_says_the_keys_of_a_menu_as_they_are_pressed() {
    assert_eq!(shortcut(Some("S"), Some(0.0)).as_deref(), Some("cmd+s"));
    assert_eq!(shortcut(Some("S"), Some(1.0)).as_deref(), Some("shift+cmd+s"));
    assert_eq!(shortcut(Some("F"), Some(12.0)).as_deref(), Some("ctrl+f"));
    assert_eq!(shortcut(Some("\u{f704}"), Some(0.0)), None);
    assert_eq!(shortcut(None, Some(0.0)), None);
    assert_eq!(shortcut(Some("F"), Some(24.0)), None);
  }

  #[test]
  fn look_tells_a_tab_from_a_radio_button_and_a_row_by_its_list() {
    assert_eq!(kind_of("AXRadioButton", "", "AXTabGroup"), UIA_TabItemControlTypeId);
    assert_eq!(
      kind_of("AXRadioButton", "", "AXRadioGroup"),
      UIA_RadioButtonControlTypeId
    );
    assert_eq!(kind_of("AXRow", "AXOutlineRow", "AXOutline"), UIA_TreeItemControlTypeId);
    assert_eq!(kind_of("AXRow", "AXTableRow", "AXTable"), UIA_DataItemControlTypeId);
    let collection = kind_of("AXOpaqueProviderGroup", "AXOpaqueProviderGrid", "AXScrollArea");
    assert_eq!(collection, UIA_ListControlTypeId);
    assert_eq!(kind_of("AXNews", "", ""), UIA_CustomControlTypeId);
  }
}
