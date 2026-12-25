use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use lurq::components::{Column, Stack};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::browser::{
  AddressRow, AgentRow, Answer, At, Does, Fault, InUse, Instead, OnTab, Press, Tab, Tabs, Uses, Who, Why,
};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::words::{address, is_on_this_pc, site};
use url::Url;

use crate::support::Screen;

const PANE: (u32, u32) = (520, 400);
const ALL: Dimension = Dimension::Pct(100.0);
const OFFICE: &str = "https://harbour-office.example/berths?month=1#today";

type Heard<T> = Arc<Mutex<Vec<T>>>;

fn hears<T: Send + 'static>() -> (Heard<T>, Arc<dyn Fn(T) + Send + Sync>) {
  let heard: Heard<T> = Arc::default();
  let adds = heard.clone();
  (heard, Arc::new(move |what| adds.lock().unwrap().push(what)))
}

fn take<T>(heard: &Heard<T>) -> Vec<T> {
  std::mem::take(&mut heard.lock().unwrap())
}

fn parsed(address: &str) -> Url {
  Url::parse(address).unwrap()
}

fn tab(number: u64, name: &str) -> Tab {
  Tab {
    number,
    name: Some(name.into()),
    who: Who::You,
  }
}

fn row(address: &str, on_press: &Arc<dyn Fn(Press) + Send + Sync>) -> AddressRow {
  AddressRow {
    address: address.into(),
    can_go_back: true,
    can_go_forward: false,
    loads: false,
    is_refused: false,
    is_shared: None,
    zoom_percent: None,
    can_be_closed: false,
    asks_for_focus: 0,
    on_press: on_press.clone(),
  }
}

/// What `now` holds, drawn anew with each change of it.
fn shows<T: Clone + Send + Sync + 'static>(size: (u32, u32), now: &Signal<T>) -> Screen
where
  Element: From<T>,
{
  let now = now.clone();
  Screen::of(size, move |_| {
    let shown = Element::from(now.get());
    let elsewhere = quiet("Elsewhere").id("elsewhere");
    Column::new().size(ALL, ALL).child(shown).child(elsewhere).into()
  })
}

#[test]
fn browser_knows_which_servers_are_on_this_pc() {
  for here in [
    "http://localhost:8080",
    "https://LOCALHOST/",
    "http://ferry.localhost:3000/",
    "http://localhost.:3000/",
    "http://127.0.0.1/",
    "http://127.8.9.1:5000",
    "http://2130706433/",
    "http://[::1]:3000",
    "http://[::ffff:127.0.0.1]/",
    "http://0.0.0.0:8000/",
  ] {
    assert!(is_on_this_pc(&parsed(here)), "{here}");
  }
  for elsewhere in [
    "https://example.com/localhost:8080",
    "https://localhost.example.com/",
    "https://localhost@example.com/",
    "http://loсalhost:8080/",
    "http://notlocalhost/",
    "http://192.168.1.5:8080/",
    "file:///C:/x.html",
  ] {
    assert!(!is_on_this_pc(&parsed(elsewhere)), "{elsewhere}");
  }
}

#[test]
fn browser_says_an_address_as_short_as_it_can_be_told() {
  for (whole, says) in [
    ("http://localhost:8080/", "localhost:8080"),
    ("http://localhost:8080/import", "localhost:8080/import"),
    ("https://harbour-office.example/", "harbour-office.example"),
    (OFFICE, "harbour-office.example/berths?month=1#today"),
    (
      "https://harbour-office.example/?month=1",
      "harbour-office.example/?month=1",
    ),
    ("http://harbour-office.example/", "http://harbour-office.example"),
    ("https://bank.example:secret@evil.example/", "evil.example"),
    ("https://аррӏе.example/", "xn--80ak6aa92e.example"),
    ("about:blank", ""),
    ("file:///C:/x.html", ""),
  ] {
    assert_eq!(address(&parsed(whole)), says, "{whole}");
  }
  assert_eq!(
    site(&parsed("https://harbour-office.example:8443/a")),
    "harbour-office.example:8443"
  );
}

#[test]
fn browser_shows_the_whole_address_to_whoever_is_in_it() {
  let (heard, on_press) = hears();
  let now = Signal::new(row(OFFICE, &on_press));
  let mut screen = shows(PANE, &now);
  let value = |screen: &mut Screen| screen.value("browser-address");
  assert_eq!(value(&mut screen), "harbour-office.example/berths?month=1#today");
  screen.click("browser-address");
  screen.settle();
  assert_eq!(value(&mut screen), OFFICE);
  screen.write("localhost:3000");
  assert_eq!(value(&mut screen), "localhost:3000", "all of it was selected");

  now.set(row("https://elsewhere.example/", &on_press));
  screen.settle();
  assert_eq!(
    value(&mut screen),
    "localhost:3000",
    "what is typed stays wherever the page goes"
  );
  screen.key("Esc");
  assert_eq!(value(&mut screen), "https://elsewhere.example/");
  screen.write("  localhost:3000 ");
  screen.key("Enter");
  assert_eq!(take(&heard), [Press::Go("localhost:3000".to_owned())]);
  now.set(row("http://localhost:3000/", &on_press));
  screen.click("elsewhere");
  screen.settle();
  assert_eq!(value(&mut screen), "localhost:3000");

  screen.click("browser-address");
  screen.key("Ctrl+A");
  screen.key("Backspace");
  screen.key("Enter");
  assert!(take(&heard).is_empty(), "nothing leads nowhere");
}

#[test]
fn browser_tells_when_what_was_refused_is_given_up() {
  let (heard, on_press) = hears();
  let refused = AddressRow {
    is_refused: true,
    ..row(OFFICE, &on_press)
  };
  let mut screen = shows(PANE, &Signal::new(refused));
  for leaves in ["Esc", "a press elsewhere"] {
    screen.click("browser-address");
    screen.write("ferries of the north");
    screen.key("Enter");
    assert_eq!(take(&heard), [Press::Go("ferries of the north".to_owned())]);
    match leaves {
      "Esc" => screen.key(leaves),
      _ => screen.click("elsewhere"),
    }
    assert_eq!(take(&heard), [Press::GiveUp], "{leaves}");
    screen.click("elsewhere");
    take(&heard);
  }
}

#[test]
fn browser_asks_for_an_address_once_each_time() {
  let (_, on_press) = hears();
  let asks = |number| AddressRow {
    asks_for_focus: number,
    ..row("", &on_press)
  };
  let now = Signal::new(asks(0));
  let mut screen = shows(PANE, &now);
  assert_eq!(screen.focus(), None);
  now.set(asks(1));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));
  screen.click("elsewhere");
  now.set(AddressRow { loads: true, ..asks(1) });
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("elsewhere"));
  now.set(asks(2));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-address"));
}

#[test]
fn browser_says_what_was_pressed_beside_the_address() {
  let (heard, on_press) = hears();
  let now = Signal::new(AddressRow {
    can_go_forward: true,
    is_shared: Some(false),
    zoom_percent: Some(100),
    can_be_closed: true,
    ..row(OFFICE, &on_press)
  });
  let mut screen = shows(PANE, &now);
  for (id, press) in [
    ("browser-back", Press::Back),
    ("browser-forward", Press::Forward),
    ("browser-reload", Press::Reload),
  ] {
    screen.click(id);
    assert_eq!(take(&heard), [press], "{id}");
  }
  for (id, press) in [
    ("browser-open-outside", Press::OpenOutside),
    ("browser-copy-address", Press::CopyAddress),
    ("browser-sign-out", Press::SignOut),
    ("browser-close-page", Press::Close),
  ] {
    screen.click("browser-more");
    screen.settle();
    screen.click(id);
    screen.settle();
    assert_eq!(take(&heard), [press], "{id}");
    assert!(!screen.is_there(id));
  }
  screen.click("browser-more");
  screen.settle();
  screen.double_click("browser-zoom-in");
  screen.click("browser-zoom-out");
  assert_eq!(take(&heard), [Press::ZoomIn, Press::ZoomIn, Press::ZoomOut]);
  screen.key("Esc");
  screen.settle();

  assert_eq!(screen.label("browser-who"), "Who may work here: Only you");
  screen.click("browser-who");
  screen.settle();
  assert_eq!(screen.said("browser-only-you", "a11y_checked").as_deref(), Some("true"));
  screen.click("browser-you-and-agents");
  assert_eq!(take(&heard), [Press::Shares(true)]);

  now.set(AddressRow {
    loads: true,
    can_go_back: false,
    ..row(OFFICE, &on_press)
  });
  screen.settle();
  assert!(!screen.is_there("browser-reload") && !screen.is_there("browser-who"));
  screen.click("browser-back");
  screen.click("browser-stop");
  assert_eq!(take(&heard), [Press::StopLoading]);
}

#[test]
fn browser_that_goes_nowhere_yet_has_nothing_to_press() {
  let (heard, on_press) = hears();
  let mut screen = shows(
    PANE,
    &Signal::new(AddressRow {
      can_go_back: false,
      ..row("", &on_press)
    }),
  );
  for id in ["browser-back", "browser-forward", "browser-reload"] {
    screen.click(id);
  }
  screen.click("browser-more");
  screen.settle();
  for id in ["browser-open-outside", "browser-copy-address", "browser-sign-out"] {
    screen.click(id);
  }
  assert!(take(&heard).is_empty());
}

fn many() -> Arc<[Tab]> {
  let names = [
    "Harbour and Skerry Island, timetable",
    "Berths in January",
    "csv - Rust",
    "Parcels",
    "Ferry times",
  ];
  (1..).zip(names).map(|(number, name)| tab(number, name)).collect()
}

#[test]
fn browser_shows_the_tabs_that_fit_and_the_one_in_front() {
  let (heard, on_press) = hears();
  let of = |front| Tabs {
    tabs: many(),
    front,
    on_press: on_press.clone(),
  };
  let now = Signal::new(of(1));
  let mut screen = shows((480, 400), &now);
  screen.settle();
  assert_eq!(screen.ids("browser-tab-"), ["browser-tab-1", "browser-tab-2"]);
  assert_eq!(screen.label("browser-more-pages"), "3 more pages");
  assert_eq!(screen.said("browser-tab-1", "a11y_selected").as_deref(), Some("true"));
  screen.click("browser-more-pages");
  screen.settle();
  screen.click("browser-page-5");
  assert_eq!(take(&heard), [OnTab::Front(5)]);
  now.set(of(5));
  screen.settle();
  assert!(screen.is_there("browser-tab-5"), "{:?}", screen.ids("browser-tab-"));
  assert!(screen.sticks_out_of("browser-tabs").is_empty());

  screen.click("browser-tab-1");
  screen.click("browser-close-5");
  assert_eq!(take(&heard), [OnTab::Front(1), OnTab::Close(5)]);
  let (x, y) = screen.bounds("browser-tab-1").center();
  screen.click_at(x, y, lurq::app::events::MouseButton::Middle, 1);
  assert_eq!(take(&heard), [OnTab::Close(1)]);

  screen.resize(1200, 400);
  screen.settle();
  assert_eq!(screen.ids("browser-tab-").len(), 5);
  assert!(!screen.is_there("browser-more-pages"));
}

/// What moves under the pointer as a tab goes must not go as well.
#[test]
fn browser_closes_one_tab_for_a_double_click() {
  let tabs = Signal::new(Vec::from(&*many()));
  let shown = tabs.clone();
  let on_press: Arc<dyn Fn(OnTab) + Send + Sync> = Arc::new({
    let tabs = tabs.clone();
    move |press| {
      if let OnTab::Close(number) = press {
        tabs.update(|tabs| tabs.retain(|tab| tab.number != number));
      }
    }
  });
  let mut screen = Screen::of((1200, 300), move |_| {
    let tabs = shown.get();
    Tabs {
      front: tabs.first().map_or(0, |tab| tab.number),
      tabs: tabs.into(),
      on_press: on_press.clone(),
    }
    .into()
  });
  screen.settle();
  screen.double_click("browser-close-1");
  screen.settle();
  assert_eq!(tabs.get_untracked().len(), 4);
}

#[test]
fn browser_renders_only_the_tab_that_has_changed() {
  let (_, on_press) = hears();
  let of = |tabs: Vec<Tab>| Tabs {
    tabs: tabs.into(),
    front: 1,
    on_press: on_press.clone(),
  };
  let now = Signal::new(of(vec![tab(1, "One"), tab(2, "Two"), tab(3, "Three")]));
  let mut screen = shows(PANE, &now);
  let renders = screen.renders(|_| now.set(of(vec![tab(1, "One"), tab(2, "Other"), tab(3, "Three")])));
  let of_tabs: BTreeMap<_, _> = renders.iter().filter(|(name, _)| name.contains("OneTab")).collect();
  assert_eq!(of_tabs.values().copied().sum::<usize>(), 1, "{renders:?}");
}

#[test]
fn browser_says_why_there_is_no_page_and_what_can_be_done() {
  let (heard, on_press) = hears();
  let no_answer = |is_here, was_of: Option<&str>| Why::NoAnswer {
    site: "localhost:8080".into(),
    is_here,
    was_of: was_of.map(Arc::from),
  };
  let cases = [
    (Why::NoInternet, "No internet", vec![]),
    (
      Why::NotThere {
        site: "harbour-offise.example".into(),
      },
      "harbour-offise.example does not exist",
      vec![],
    ),
    (
      no_answer(true, None),
      "The page comes as soon as the server runs.",
      vec![("browser-load-again", Does::LoadAgain)],
    ),
    (
      no_answer(false, None),
      "localhost:8080 does not answer",
      vec![("browser-load-again", Does::LoadAgain)],
    ),
    (
      no_answer(true, Some("Codex")),
      "The server that Codex started has ended.",
      vec![
        ("browser-start-server", Does::Start),
        ("browser-show-output", Does::ShowOutput),
      ],
    ),
    (
      Why::NotLoaded,
      "The page could not be loaded",
      vec![("browser-load-again", Does::LoadAgain)],
    ),
    (
      Why::Crashed,
      "It was loaded again twice.",
      vec![("browser-load-again", Does::LoadAgain)],
    ),
    (
      Why::Stuck,
      "A script in it does not end.",
      vec![("browser-stop-script", Does::Stop)],
    ),
    (
      Why::Certificate(Fault::Expired),
      "Its certificate has run out.",
      vec![
        ("browser-open-anyway", Does::OpenAnyway),
        ("browser-go-back", Does::Back),
      ],
    ),
  ];
  for (why, says, buttons) in cases {
    let instead = Instead {
      why: why.clone(),
      on_press: on_press.clone(),
    };
    let mut screen = Screen::of(PANE, move |_| Element::from(instead.clone()));
    assert!(screen.shows(says), "{why:?}: {}", screen.texts());
    for (id, does) in &buttons {
      screen.click(id);
      assert_eq!(take(&heard), [*does], "{why:?}");
    }
    let mut there = screen.ids("browser-");
    there.retain(|id| !id.ends_with("-label"));
    assert_eq!(there.len(), buttons.len() + 1, "{there:?}");
  }
}

#[test]
fn browser_keeps_a_page_in_use_open_unless_somebody_says_so() {
  let (heard, on_press) = hears();
  let is_there = Signal::new(true);
  let shown = is_there.clone();
  let mut screen = Screen::of(PANE, move |_| {
    let in_use = shown.get().then(|| InUse {
      uses: Uses::Agent("Codex".into()),
      on_press: on_press.clone(),
    });
    let page = quiet("Import").id("page");
    let page = Column::new().size(ALL, ALL).child(page);
    let below = Stack::new().width(ALL).flex(1.0).child(page).with_children(in_use);
    Column::new()
      .size(ALL, ALL)
      .child(quiet("Beside it").id("beside"))
      .child(below)
      .into()
  });
  screen.settle();
  assert!(screen.shows("Codex is using this page."));
  assert_eq!(screen.focus().as_deref(), Some("browser-keep-open"));
  screen.key("Enter");
  screen.key("Esc");
  assert_eq!(take(&heard), [Answer::Keep, Answer::Keep]);
  screen.click("browser-close-anyway");
  assert_eq!(take(&heard), [Answer::Close]);
  screen.click("beside");
  assert_eq!(
    screen.focus().as_deref(),
    Some("beside"),
    "the rest of the window works on"
  );
  is_there.set(false);
  screen.settle();
  assert!(!screen.is_there("browser-in-use"));
}

#[test]
fn browser_lets_one_take_a_page_over_and_give_it_back() {
  let (heard, tells) = hears();
  let on_press: Arc<dyn Fn() + Send + Sync> = Arc::new(move || tells(()));
  let of = |at| AgentRow {
    agent: "Codex".into(),
    at,
    on_press: on_press.clone(),
  };
  let now = Signal::new(of(At::Works));
  let mut screen = shows(PANE, &now);
  for (at, says, button) in [
    (At::Works, "is using this page", "Take over"),
    (At::Waits, "waits while you use this page", "Take over"),
    (At::Out, "is out of this page", "Give back"),
  ] {
    now.set(of(at));
    screen.settle();
    assert!(screen.shows(says), "{at:?}");
    assert_eq!(screen.text("browser-take-over"), button);
    screen.click("browser-take-over");
    assert_eq!(take(&heard).len(), 1);
  }
}
