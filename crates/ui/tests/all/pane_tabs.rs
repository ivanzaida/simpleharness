use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use lurq::app::events::MouseButton;
use lurq::components::Column;
use lurq::core::Signal;
use simpleharness_link::changes::Lines;
use simpleharness_ui::dot::Dot;
use simpleharness_ui::pane::{Choice, Choices, PaneTabs, Press, Tab, framed};

use crate::support::Screen;

const NAMES: [&str; 6] = [
  "Changes",
  "Browser",
  "Helpers",
  "Background tasks",
  "departures_and_arrivals_of_all_harbours.rs",
  "csv.rs",
];

type Heard = Arc<Mutex<Vec<Press>>>;
type OnPress = Arc<dyn Fn(Press) + Send + Sync>;

fn hears() -> (Heard, OnPress) {
  let heard = Heard::default();
  let adds = heard.clone();
  (heard, Arc::new(move |press| adds.lock().unwrap().push(press)))
}

fn take(heard: &Heard) -> Vec<Press> {
  std::mem::take(&mut heard.lock().unwrap())
}

fn tab(at: usize) -> Tab {
  Tab {
    key: at.to_string().into(),
    symbol: "file-diff",
    name: NAMES[at].into(),
    whole: None,
    keeps_ctrl_enter: false,
    dot: None,
  }
}

fn choice(key: &str, value: Option<&str>, lines: Option<Lines>) -> Choice {
  Choice {
    key: key.into(),
    symbol: "bot",
    name: key.into(),
    value: value.map(Into::into),
    lines,
  }
}

fn can_be_opened() -> Arc<[Choice]> {
  let lines = Lines { added: 23, removed: 1 };
  [
    choice("changes", None, Some(lines)),
    choice("browser", None, None),
    choice("tasks", Some("1 running"), None),
  ]
  .into()
}

fn of(tabs: &[usize], front: usize, on_press: &OnPress) -> PaneTabs {
  PaneTabs {
    id: "pane".into(),
    tabs: tabs.iter().map(|at| tab(*at)).collect(),
    front: tabs.contains(&front).then(|| front.to_string().into()),
    adds: can_be_opened(),
    is_large: false,
    focus_goes_elsewhere: false,
    on_press: on_press.clone(),
  }
}

fn shows(wide: u32, now: &Signal<PaneTabs>) -> Screen {
  let now = now.clone();
  let mut screen = Screen::of((wide, 400), move |_| {
    Column::new()
      .id("pane")
      .size(wide as f32, 400.0)
      .child(framed(now.get(), Column::new()))
      .into()
  });
  screen.settle();
  screen
}

fn works(wide: u32, tabs: &[usize], front: usize) -> (Screen, Signal<PaneTabs>) {
  let now = Signal::new(of(tabs, front, &hears().1));
  let on_press: OnPress = {
    let now = now.clone();
    Arc::new(move |press| {
      now.update(|now| match press {
        Press::Front(key) => now.front = Some(key),
        Press::CloseTab(key) => {
          now.tabs = now.tabs.iter().filter(|tab| tab.key != key).cloned().collect();
          if now.front.as_ref() == Some(&key) {
            now.front = now.tabs.first().map(|tab| tab.key.clone());
          }
        }
        _ => {}
      })
    })
  };
  now.update(|now| now.on_press = on_press.clone());
  (shows(wide, &now), now)
}

#[test]
fn pane_tabs_have_the_measures_of_the_drawing() {
  let now = Signal::new(of(&[0], 0, &hears().1));
  let mut screen = shows(520, &now);
  let mut of = |id: &str| {
    let bounds = screen.bounds(id);
    (bounds.x, bounds.y, bounds.width, bounds.height)
  };
  let tab = of("tab-0");
  assert_eq!((tab.0, tab.1, tab.3), (8.0, 8.0, 28.0));
  assert_eq!(of("add-to-pane"), (tab.0 + tab.2 + 4.0, 8.0, 28.0, 28.0));
  assert_eq!(of("enlarge-pane"), (452.0, 8.0, 28.0, 28.0));
  assert_eq!(of("close-pane"), (484.0, 8.0, 28.0, 28.0));
  let cross = of("close-0");
  assert_eq!((cross.0, cross.2), (tab.0 + tab.2 - 22.0, 14.0));
}

fn with_dots(tabs: &PaneTabs, dots: &[(usize, Dot)]) -> PaneTabs {
  let dotted = |tab: &Tab| Tab {
    dot: dots
      .iter()
      .find(|(at, _)| at.to_string() == *tab.key)
      .map(|(_, dot)| *dot),
    ..tab.clone()
  };
  PaneTabs {
    tabs: tabs.tabs.iter().map(dotted).collect(),
    ..tabs.clone()
  }
}

fn dots(screen: &Screen) -> Vec<(f32, f32)> {
  let painted = screen.painted().into_iter();
  let dots = painted.filter(|quad| (quad.width, quad.height) == (7.0, 7.0));
  dots
    .map(|quad| {
      let is_whole =
        quad.clip.contains(quad.x, quad.y) && quad.clip.contains(quad.x + quad.width, quad.y + quad.height);
      assert!(is_whole, "{:?} is cut by {:?}", (quad.x, quad.y), quad.clip);
      (quad.x, quad.y)
    })
    .collect()
}

fn all_but_dots(screen: &Screen) -> Vec<[f32; 4]> {
  let painted = screen.painted().into_iter();
  let others = painted.filter(|quad| (quad.width, quad.height) != (7.0, 7.0));
  others.map(|quad| [quad.x, quad.y, quad.width, quad.height]).collect()
}

#[test]
fn pane_tabs_have_a_dot_for_what_waits_behind() {
  let all = of(&[0, 1, 2, 3, 4, 5], 0, &hears().1);
  let now = Signal::new(with_dots(&all, &[(1, Dot::New)]));
  let mut screen = shows(520, &now);
  let tab = screen.bounds("tab-1");
  assert_eq!(dots(&screen), [(tab.x + 18.0, tab.y + 4.0)]);
  let mut says = |dotted: &[(usize, Dot)], id: &str| {
    now.set(with_dots(&all, dotted));
    screen.settle();
    let of_the_arrows = screen.bounds(id);
    (
      screen.said(id, "a11y_description"),
      dots(&screen) == [(of_the_arrows.x + 14.0, of_the_arrows.y + 4.0)],
    )
  };
  let (needs, new) = ((4, Dot::Needs), (5, Dot::New));
  assert_eq!(says(&[new], "more-pane"), (Some("New".to_owned()), true));
  assert_eq!(says(&[new, needs], "more-pane"), (Some("Needs you".to_owned()), true));
  assert_eq!(says(&[], "more-pane"), (Some("3 more tabs".to_owned()), false));
  assert_eq!(dots(&screen), []);

  for scale in [1.0, 1.5] {
    let now = Signal::new(all.clone());
    let mut screen = shows(520, &now);
    screen.resize((520.0 * scale) as u32, (400.0 * scale) as u32);
    screen.scale(scale);
    screen.reduce_motion();
    screen.settle();
    let (x, y) = screen.bounds("more-pane").center();
    screen.click_at(x * scale, y * scale, MouseButton::Left, 1);
    screen.settle();
    let without = all_but_dots(&screen);
    now.set(with_dots(&all, &[needs, new]));
    screen.settle();
    screen.picture(&format!("pane-tabs-dots-in-the-menu-{scale}"));
    let of_the_arrows = screen.bounds("more-pane");
    let lines = ["hidden-4", "hidden-5"].map(|id| screen.bounds(id));
    let [first, second] = lines.map(|line| (line.x + 20.0, line.y + 3.0));
    let seen = dots(&screen);
    assert_eq!(seen[0], (of_the_arrows.x + 14.0, of_the_arrows.y + 4.0), "{scale}");
    assert_eq!(seen[1..], [first, second], "{scale}");
    assert_eq!(all_but_dots(&screen), without, "{scale}");
  }
}

#[test]
fn pane_tabs_say_what_was_pressed() {
  let (heard, on_press) = hears();
  let now = Signal::new(of(&[0, 1], 0, &on_press));
  let mut screen = shows(520, &now);
  let key = |key: &str| Arc::<str>::from(key);
  for (id, press) in [
    ("tab-1", Press::Front(key("1"))),
    ("close-1", Press::CloseTab(key("1"))),
    ("enlarge-pane", Press::Enlarge),
    ("close-pane", Press::Close),
  ] {
    screen.click(id);
    assert_eq!(take(&heard), [press], "{id}");
  }
  let (x, y) = screen.bounds("tab-1").center();
  screen.click_at(x, y, MouseButton::Middle, 1);
  assert_eq!(take(&heard), [Press::CloseTab(key("1"))]);

  screen.click("add-to-pane");
  screen.settle();
  assert!(screen.text("add-changes").contains("+23"));
  assert!(screen.text("add-tasks").contains("1 running"));
  screen.click("add-browser");
  assert_eq!(take(&heard), [Press::Add(key("browser"))]);

  now.update(|now| now.is_large = true);
  screen.settle();
  assert_eq!(screen.label("enlarge-pane"), "Make smaller");
  assert_eq!(screen.said("tab-0", "a11y_selected").as_deref(), Some("true"));
}

#[test]
fn pane_tabs_keep_the_one_in_front_in_view_at_any_width() {
  let all: Vec<usize> = (0..NAMES.len()).collect();
  for wide in [320, 400, 520, 900, 1400] {
    for front in 0..all.len() {
      let (mut screen, now) = works(wide, &all, front);
      let case = format!("{front} at {wide}");
      let out = screen.sticks_out_of("tabs-of-pane");
      assert!(out.is_empty(), "{case}: {out:#?}");
      assert!(screen.is_there(&format!("tab-{front}")), "{case}");
      let (plus, larger) = (screen.bounds("add-to-pane"), screen.bounds("enlarge-pane"));
      assert!(plus.x + plus.width <= larger.x, "{case}");
      let hidden = all.len() - screen.ids("tab-").len();
      assert_eq!(screen.is_there("more-pane"), hidden > 0, "{case}");
      if hidden == 0 {
        continue;
      }
      assert!(screen.label("more-pane").starts_with(&format!("{hidden} more tab")));
      screen.click("more-pane");
      screen.settle();
      let is_line = |id: &String| id.trim_start_matches("hidden-").parse::<usize>().is_ok();
      let others: Vec<_> = screen.ids("hidden-").into_iter().filter(is_line).collect();
      assert_eq!(others.len(), hidden, "{case}");
      screen.click(&others[0]);
      screen.settle();
      let chosen = others[0].replace("hidden-", "");
      assert_eq!(now.get_untracked().front.as_deref(), Some(&*chosen), "{case}");
      assert!(screen.is_there(&format!("tab-{chosen}")), "{case}");
    }
  }
  assert_eq!(works(1400, &all, 0).0.ids("tab-").len(), all.len());
}

#[test]
fn pane_tabs_work_with_the_keys_alone() {
  let (mut screen, now) = works(900, &[0, 1, 2], 1);
  let front = |now: &Signal<PaneTabs>| now.get_untracked().front.map(|key| key.to_string());
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("tab-1"), "the one in front");
  screen.key("Right");
  assert_eq!(screen.focus().as_deref(), Some("tab-2"));
  screen.key("Enter");
  assert_eq!(front(&now).as_deref(), Some("2"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("close-2"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("add-to-pane"));
}

#[test]
fn pane_tabs_never_lose_the_focus_with_a_tab() {
  for closes in ["Delete", "the cross"] {
    let (mut screen, _now) = works(900, &[0, 1, 2], 2);
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some("tab-2"));
    for front in ["tab-0", "tab-1"] {
      if closes == "the cross" {
        screen.key("Tab");
        screen.key("Enter");
      } else {
        screen.key("Delete");
      }
      screen.settle();
      assert_eq!(screen.focus().as_deref(), Some(front), "{closes}");
    }
  }

  // One that is not in front, one that has no room any more, and none while the focus is elsewhere.
  let (mut screen, _now) = works(900, &[0, 1, 2, 3], 0);
  screen.key("Tab");
  screen.key("Right");
  screen.key("Delete");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("tab-0"));
  let (mut screen, now) = works(520, &[0, 1, 2], 0);
  screen.key("Tab");
  screen.key("End");
  assert_eq!(screen.focus().as_deref(), Some("tab-2"));
  now.update(|now| now.tabs = (4..6).map(tab).chain(now.tabs.iter().cloned()).collect());
  screen.settle();
  assert!(!screen.is_there("tab-2"));
  assert_eq!(screen.focus().as_deref(), Some("tab-0"));
  while screen.focus().as_deref() != Some("enlarge-pane") {
    screen.key("Tab");
  }
  screen.key("Delete");
  assert_eq!(now.get_untracked().tabs.len(), 5);
}

#[test]
fn pane_tabs_close_only_one_for_a_key_that_is_held() {
  let (mut screen, now) = works(900, &[0, 1, 2], 0);
  screen.key("Tab");
  for left in [2, 1] {
    for _ in 0..3 {
      screen.hold_key("Delete");
      screen.settle();
    }
    screen.let_go_of("Delete");
    assert_eq!(now.get_untracked().tabs.len(), left);
  }
}

#[test]
fn pane_tabs_close_only_one_for_a_double_click() {
  let (mut screen, now) = works(900, &[0, 1, 2], 0);
  screen.double_click("close-0");
  screen.settle();
  assert_eq!(now.get_untracked().tabs.len(), 2);
}

#[test]
fn pane_tabs_render_only_the_one_that_has_changed() {
  let on_press = hears().1;
  let now = Signal::new(of(&[0, 1, 2], 0, &on_press));
  let mut screen = shows(900, &now);
  let renders = screen.renders(|_| now.set(of(&[0, 1, 2], 1, &on_press)));
  let of_tabs: BTreeMap<_, _> = renders.iter().filter(|(name, _)| name.contains("OneTab")).collect();
  assert_eq!(of_tabs.values().copied().sum::<usize>(), 2, "{renders:?}");
}

#[test]
fn pane_choices_say_what_was_pressed() {
  let heard = Arc::<Mutex<Vec<Arc<str>>>>::default();
  let on_press: Arc<dyn Fn(Arc<str>) + Send + Sync> = {
    let heard = heard.clone();
    Arc::new(move |key| heard.lock().unwrap().push(key))
  };
  for wide in [520, 320] {
    let on_press = on_press.clone();
    let mut screen = Screen::of((wide, 400), move |_| {
      let choices = Choices {
        choices: can_be_opened(),
        on_press: on_press.clone(),
      };
      Column::new().id("pane").size(wide as f32, 400.0).child(choices).into()
    });
    let rows = ["choice-changes", "choice-browser", "choice-tasks"].map(|id| screen.bounds(id));
    for row in &rows {
      assert_eq!(
        (row.x, row.width, row.height),
        ((wide as f32 - 280.0) / 2.0, 280.0, 36.0)
      );
    }
    assert_eq!(rows[1].y - rows[0].y, 38.0);
    assert!(screen.sticks_out_of("pane").is_empty());
    assert!(screen.text("choice-changes").contains("+23"));
    screen.key("Tab");
    screen.key("Tab");
    screen.key("Enter");
    assert_eq!(std::mem::take(&mut *heard.lock().unwrap()), ["browser".into()]);
  }
}
