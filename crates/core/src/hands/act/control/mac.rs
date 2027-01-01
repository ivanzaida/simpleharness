use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use super::{AT_ITS_END, Asked, Failed, NO_VALUE, NOT_BY_CONTROL, refused, takes_none};
use crate::hands::Trouble;
use crate::hands::act::automation::ANCESTORS;
use crate::hands::act::{NAMES_TOLD, OFF, ONLY_A_NUMBER, READ_ONLY, Went, lines, not_among, out_of_range};
use crate::hands::look::Element;
use crate::hands::mac::ax::{self, Answer, Fault, Value};

const NOTHING_TO_PRESS: &str = "It has nothing that can be pressed. Use `click` for it.";
const HOLDS_A_MENU: &str = "It only opens a menu. Look inside it with `inside`, and press what you mean there: it does not have \
                            to be open.";
const IS_PRESSED: [&str; 3] = ["AXPress", "AXPick", "AXConfirm"];
const LISTS: [&str; 4] = ["AXTable", "AXOutline", "AXList", "AXBrowser"];
/// These hold their menu open, and the app says nothing of the press before it is closed.
const OPEN_A_MENU: [&str; 2] = ["AXPopUpButton", "AXMenuButton"];
const LONGEST_PRESS: Duration = Duration::from_secs(2);
const LONGEST_WITH_A_MENU: Duration = Duration::from_millis(400);
const MENU_COMES_WITHIN: Duration = Duration::from_secs(1);
const MOST_ROWS: usize = 2000;
const MOST_IN_A_ROW: usize = 40;
/// What a text moves by with one line of the wheel, in points.
const LINE: f64 = 16.0;
const LINE_IF_NOBODY_KNOWS: f64 = 0.02;

/// Each bar that is to move, and by which share of its way with one line.
pub struct Scroller(Vec<(Element, f64)>);

struct Kind {
  role: String,
  subrole: String,
}

impl Kind {
  /// What a person chooses with a click, while two of them would open it.
  fn is_one_of_many(&self) -> bool {
    ["AXRow", "AXOutlineRow", "AXCell"].contains(&&*self.role)
  }

  fn is_on_or_off(&self) -> bool {
    ["AXCheckBox", "AXRadioButton", "AXDisclosureTriangle"].contains(&&*self.role) || self.subrole == "AXSwitch"
  }

  fn longest_press(&self) -> Duration {
    match OPEN_A_MENU.contains(&&*self.role) {
      true => LONGEST_WITH_A_MENU,
      false => LONGEST_PRESS,
    }
  }
}

impl Asked {
  pub fn press(&self) -> Result<Went, Failed> {
    let kind = self.kind_if_on()?;
    let element = &*self.element;
    let is_of_a_menu = ["AXMenuBarItem", "AXMenuItem"].contains(&&*kind.role);
    if is_of_a_menu && menu_in(element).is_some_and(|menu| !menu.elements("AXChildren").is_empty()) {
      return Err(refused(HOLDS_A_MENU));
    }
    if kind.is_one_of_many()
      && let Some(chosen) = self.select(element)
    {
      return chosen;
    }
    let actions = element.actions();
    let Some(action) = IS_PRESSED
      .iter()
      .find(|action| actions.iter().any(|known| known == *action))
    else {
      return self.select(element).unwrap_or_else(|| Err(refused(NOTHING_TO_PRESS)));
    };
    let value = || element.get("AXValue").ok().and_then(|value| value.number());
    let before = kind.is_on_or_off().then(value).flatten();
    if !self.does(|| element.does(action, kind.longest_press()))? {
      return Ok(Went::NotTold);
    }
    Ok(Went::arrived_if(before.is_some() && value() != before))
  }

  /// `None` if it cannot be chosen.
  fn select(&self, element: &Element) -> Option<Result<Went, Failed>> {
    let deed = match element.can_set("AXSelected") {
      true => self.does(|| element.set("AXSelected", &Value::of_flag(true))),
      false => {
        let around = element.element("AXParent")?;
        let all = ["AXSelectedRows", "AXSelectedChildren"];
        let selected = all.iter().find(|selected| around.can_set(selected))?;
        self.does(|| around.set(selected, &Value::of_elements(std::slice::from_ref(element))))
      }
    };
    Some(deed.map(|()| Went::arrived_if(element.flag("AXSelected") == Some(true))))
  }

  pub fn set(&self, value: &str) -> Result<Went, Failed> {
    let kind = self.kind_if_on()?;
    if kind.role == "AXPopUpButton" {
      return self.choose_in_the_menu(value);
    }
    if LISTS.contains(&&*kind.role) {
      return self.choose_a_row(value);
    }
    let element = &*self.element;
    let now = match element.get("AXValue") {
      Ok(now) => Some(now),
      Err(Fault::HasNone) => None,
      Err(fault) => return Err(Failed::NothingDone(self.trouble(fault))),
    };
    let can_be_set = element.can_set("AXValue");
    let is_number = now
      .as_ref()
      .is_some_and(|now| now.text().is_none() && now.number().is_some());
    let is_a_date = now.as_ref().is_some_and(Value::is_a_date);
    if kind.is_on_or_off() || is_a_date || !can_be_set && !has_text(&kind.role) && !is_number {
      return Err(refused(NO_VALUE));
    }
    if !can_be_set {
      return Err(refused(READ_ONLY));
    }
    match (is_number, value.trim().parse()) {
      (true, Ok(number)) => self.set_number(number),
      (true, Err(_)) => Err(refused(ONLY_A_NUMBER)),
      (false, _) => self.set_text(value),
    }
  }

  fn set_number(&self, number: f64) -> Result<Went, Failed> {
    let element = &*self.element;
    let end = |which| element.get(which).ok().and_then(|end| end.number());
    let (least, most) = (end("AXMinValue"), end("AXMaxValue"));
    if let (Some(least), Some(most)) = (least, most)
      && !(least..=most).contains(&number)
    {
      return Err(Failed::NothingDone(out_of_range(least, most)));
    }
    self.does(|| element.set("AXValue", &Value::of_number(number)))?;
    let now = element.get("AXValue").ok().and_then(|now| now.number());
    Ok(Went::read_back_if(now.is_some_and(|now| (now - number).abs() < 1e-6)))
  }

  fn set_text(&self, value: &str) -> Result<Went, Failed> {
    let element = &*self.element;
    let text = lines(value);
    self.does(|| element.set("AXValue", &Value::of_text(&text)))?;
    let now = element.text("AXValue").unwrap_or_default();
    Ok(Went::read_back_if(lines(&now) == text))
  }

  /// Its names are there only while it is open.
  fn choose_in_the_menu(&self, name: &str) -> Result<Went, Failed> {
    let element = &*self.element;
    if element.text("AXValue").as_deref() == Some(name) {
      return Ok(Went::Arrived);
    }
    let was_open = menu_in(element).is_some();
    if !was_open {
      self.does(|| element.does("AXPress", LONGEST_WITH_A_MENU))?;
    }
    let ends = Instant::now() + MENU_COMES_WITHIN;
    let menu = loop {
      match menu_in(element) {
        Some(menu) => break menu,
        None if Instant::now() >= ends => return Ok(Went::NotTold),
        None => thread::sleep(Duration::from_millis(20)),
      }
    };
    let items = menu.elements("AXChildren").into_iter().take(MOST_ROWS);
    let items: Vec<_> = items
      .filter_map(|item| Some((item.text("AXTitle").filter(|title| !title.is_empty())?, item)))
      .collect();
    let Some(item) = named(&items, name) else {
      let _ = menu.does("AXCancel", LONGEST_WITH_A_MENU);
      return Err(takes_none(&names(items), NO_VALUE));
    };
    if item.flag("AXEnabled") == Some(false) {
      let _ = menu.does("AXCancel", LONGEST_WITH_A_MENU);
      return Err(refused(OFF));
    }
    self.does(|| item.does("AXPress", LONGEST_PRESS))?;
    Ok(Went::arrived_if(
      element.text("AXValue").is_some_and(|now| is_same(&now, name)),
    ))
  }

  fn choose_a_row(&self, name: &str) -> Result<Went, Failed> {
    let element = &*self.element;
    let mut rows = element.elements("AXRows");
    if rows.is_empty() {
      rows = element.elements("AXChildren");
    }
    let rows: Vec<_> = rows
      .into_iter()
      .take(MOST_ROWS)
      .filter_map(|row| Some((first_text_in(&row)?, row)))
      .collect();
    let chosen = named(&rows, name).and_then(|row| self.select(row));
    chosen.unwrap_or_else(|| {
      let names = names(rows);
      Err(match names.is_empty() {
        true => refused(NO_VALUE),
        false => Failed::NothingDone(not_among(&names)),
      })
    })
  }

  /// By one notch, and `found` is the same for all of them: at its end the list around it would go on scrolling.
  pub fn scroll(&self, found: &OnceLock<Scroller>, down: i32, right: i32) -> Result<Went, Failed> {
    let scroller = match found.get() {
      Some(scroller) => scroller,
      None => {
        let scroller = self.scroller(down, right)?;
        found.get_or_init(|| scroller)
      }
    };
    let place = || -> Vec<_> { scroller.0.iter().map(|(bar, _)| place_of(bar)).collect() };
    let before = place();
    self.leave.scroll(&self.view, || {
      for (bar, share) in &scroller.0 {
        let to = (place_of(bar).unwrap_or_default() + share).clamp(0.0, 1.0);
        self.result(bar.set("AXValue", &Value::of_number(to)))?;
      }
      // It says that it scrolls, and does not.
      match place() == before {
        true => Err(refused(NOT_BY_CONTROL)),
        false => Ok(()),
      }
    })?;
    Ok(Went::Arrived)
  }

  fn scroller(&self, down: i32, right: i32) -> Result<Scroller, Failed> {
    let mut is_at_its_end = false;
    let areas = self.element.with_all_around().take(ANCESTORS);
    for area in areas.filter(|element| element.role() == "AXScrollArea") {
      let mut bars = Vec::new();
      for (notches, which, is_down) in [
        (down, "AXVerticalScrollBar", true),
        (right, "AXHorizontalScrollBar", false),
      ] {
        let bar = area.element(which).filter(|_| notches != 0);
        let Some(bar) = bar.filter(|bar| bar.flag("AXEnabled") != Some(false) && bar.can_set("AXValue")) else {
          continue;
        };
        let Some(at) = place_of(&bar) else { continue };
        let is_at_this_end = if notches > 0 { at >= 1.0 } else { at <= 0.0 };
        match is_at_this_end {
          true => is_at_its_end = true,
          false => bars.push((bar, f64::from(notches.signum()) * share_of_a_line(&area, is_down))),
        }
      }
      if !bars.is_empty() {
        return Ok(Scroller(bars));
      }
    }
    Err(refused(if is_at_its_end { AT_ITS_END } else { NOT_BY_CONTROL }))
  }

  fn kind_if_on(&self) -> Result<Kind, Failed> {
    let said = self.element.get_all(&["AXRole", "AXSubrole", "AXEnabled"]);
    let said = said.map_err(|fault| Failed::NothingDone(self.trouble(fault)))?;
    let text = |at: usize| said[at].as_ref().and_then(Value::text).unwrap_or_default();
    match said[2].as_ref().and_then(Value::flag) {
      Some(false) => Err(refused(OFF)),
      _ => Ok(Kind {
        role: text(0),
        subrole: text(1),
      }),
    }
  }

  fn does<T>(&self, deed: impl FnOnce() -> Answer<T>) -> Result<T, Failed> {
    self.result(self.leave.run(&self.view, deed)?)
  }

  fn result<T>(&self, result: Answer<T>) -> Result<T, Failed> {
    result.map_err(|fault| Failed::Halfway(self.trouble(fault)))
  }

  fn trouble(&self, fault: Fault) -> Trouble {
    let app = self.app.clone();
    match fault {
      Fault::Gone => Trouble::Changed,
      Fault::Late => Trouble::Hangs { app },
      fault => Trouble::Refused(format!("{app} did not take it: {fault}.")),
    }
  }
}

fn has_text(role: &str) -> bool {
  ["AXTextField", "AXTextArea", "AXComboBox"].contains(&role)
}

fn menu_in(element: &Element) -> Option<Element> {
  let mut inside = element.elements("AXChildren").into_iter();
  inside.find(|inside| inside.role() == "AXMenu")
}

fn place_of(bar: &Element) -> Option<f64> {
  bar.get("AXValue").ok()?.number()
}

fn share_of_a_line(area: &Element, is_down: bool) -> f64 {
  let length = |element: &Element| {
    let area = element.area()?;
    Some(f64::from(if is_down { area.height } else { area.width }))
  };
  let contents = area.elements("AXContents");
  let all = contents.iter().filter_map(length).reduce(f64::max);
  match (all, length(area)) {
    (Some(all), Some(seen)) if all > seen => (LINE / (all - seen)).min(1.0),
    _ => LINE_IF_NOBODY_KNOWS,
  }
}

fn is_same(one: &str, other: &str) -> bool {
  one.to_lowercase() == other.to_lowercase()
}

fn named<'all>(all: &'all [(String, Element)], name: &str) -> Option<&'all Element> {
  let exactly = all.iter().find(|(known, _)| known == name);
  let nearly = || all.iter().find(|(known, _)| is_same(known.trim(), name.trim()));
  exactly.or_else(nearly).map(|(_, element)| element)
}

fn names(all: Vec<(String, Element)>) -> Vec<String> {
  all.into_iter().map(|(name, _)| name).take(NAMES_TOLD).collect()
}

/// A row has no name of its own, and a person goes by what stands first in it.
fn first_text_in(row: &Element) -> Option<String> {
  let mut waiting = vec![row.clone()];
  for _ in 0..MOST_IN_A_ROW {
    let element = waiting.pop()?;
    let said = element
      .get_all(&["AXTitle", "AXValue", "AXDescription", "AXChildren"])
      .ok()?;
    let texts = said[..3].iter().flatten().filter_map(ax::Value::text);
    if let Some(text) = texts.map(|text| text.trim().to_owned()).find(|text| !text.is_empty()) {
      return Some(text);
    }
    let inside = said[3].as_ref().map(Value::elements).unwrap_or_default();
    waiting.extend(inside.into_iter().rev());
  }
  None
}
