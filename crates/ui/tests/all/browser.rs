use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::components::{Column, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::browser::{
  AddressRow, AgentRow, Answer, At, Choice, Chosen, Command, Does, Fault, Given, InUse, Instead, LeftBehind, OnTab,
  Opened, Opens, PageAsks, Picker, Picks, PlaceInPage, Press, Question, Tab, Tabs, Uses, Who, Why, Wish,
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

type Answers = Arc<dyn Fn(u64, Given, bool) + Send + Sync>;

fn hears_answers() -> (Heard<(Given, bool)>, Answers) {
  let (heard, tells) = hears();
  (heard, Arc::new(move |_, given, lasts| tells((given, lasts))))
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
    field: ElementRef::new(),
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
  assert_eq!(take(&heard), [Press::IsIn, Press::Go("localhost:3000".to_owned())]);
  now.set(row("http://localhost:3000/", &on_press));
  screen.click("elsewhere");
  screen.settle();
  assert_eq!(value(&mut screen), "localhost:3000");

  screen.click("browser-address");
  screen.key("Ctrl+A");
  screen.key("Backspace");
  screen.key("Enter");
  assert_eq!(take(&heard), [Press::IsIn], "nothing leads nowhere");
  for key in ["Ctrl+Enter", "Shift+Enter"] {
    screen.key(key);
    assert_eq!(screen.focus().as_deref(), Some("browser-address"), "{key}");
  }
}

#[test]
fn browser_can_select_part_of_the_address_as_its_tip_goes() {
  let (_, on_press) = hears();
  let now = Signal::new(row(OFFICE, &on_press));
  let mut screen = shows(PANE, &now);
  let field = screen.bounds("browser-address");
  screen.hold_down("browser-address");
  let (_, y) = field.center();
  screen.hover_at(field.x + 10.0, y);
  screen.let_go_at(field.x + 10.0, y);
  screen.write("!");
  let written = screen.value("browser-address");
  assert!(
    written.starts_with('!') && written.len() > 1 && written.len() < OFFICE.len(),
    "{written}"
  );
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
    assert_eq!(
      take(&heard),
      [Press::IsIn, Press::Go("ferries of the north".to_owned())]
    );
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
      asks_for_focus: 0,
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

fn asks(asks: Question, on_press: &Answers) -> PageAsks {
  PageAsks {
    number: 1,
    site: "localhost:8080".into(),
    asks,
    can_be_hushed: false,
    asks_for_focus: 0,
    on_press: on_press.clone(),
  }
}

fn asks_over_a_page(size: (u32, u32), now: &Signal<PageAsks>) -> Screen {
  let now = now.clone();
  Screen::of(size, move |_| {
    let page = Column::new().size(ALL, ALL).child(quiet("Import").id("page"));
    let below = Stack::new()
      .width(ALL)
      .flex(1.0)
      .min_height(0.0)
      .child(page)
      .child(Element::from(now.get()));
    Column::new()
      .size(ALL, ALL)
      .child(quiet("Beside it").id("beside"))
      .child(below)
      .into()
  })
}

#[test]
fn browser_says_first_who_asks_and_in_our_words() {
  let (_, on_press) = hears_answers();
  let text = || "localhost:3000 says: Press OK".into();
  let says = Question::Says { text: text() };
  let certificate = Question::Certificate {
    fault: Fault::Expired,
    to: "a\u{202e}b".into(),
    by: "x".repeat(5_000).into(),
  };
  for (what, title, of_no_site) in [
    (says, "localhost:8080 says", "This page says"),
    (
      Question::Confirm { text: text() },
      "localhost:8080 asks",
      "This page asks",
    ),
    (
      Question::Prompt {
        text: text(),
        suggested: "".into(),
      },
      "localhost:8080 asks",
      "This page asks",
    ),
    (
      Question::SignIn,
      "localhost:8080 wants a name and a password",
      "This page wants a name and a password",
    ),
    (Question::Leave, "localhost:8080", "This page asks"),
    (certificate, "localhost:8080", "This page asks"),
    (Question::Wishes(Wish::Camera), "localhost:8080", "This page asks"),
  ] {
    for (site, title) in [("localhost:8080", title), ("", of_no_site)] {
      let asks = PageAsks {
        site: site.into(),
        ..asks(what.clone(), &on_press)
      };
      let mut screen = asks_over_a_page(PANE, &Signal::new(asks));
      screen.settle();
      assert!(screen.text("browser-asks").starts_with(title), "{what:?}");
      assert_eq!(screen.label("browser-asks"), title);
      assert_eq!(screen.focus(), None, "it takes no focus by itself");
      assert!(!screen.texts().contains('\u{202e}'));
      assert!(screen.in_view("browser-asks-main"), "{what:?}");
    }
  }
}

#[test]
fn browser_asks_whatever_a_page_says() {
  let (heard, on_press) = hears_answers();
  for text in [
    "a ".repeat(100_000),
    "x".repeat(10_000),
    "line\r\n".repeat(500),
    "\u{5de}\u{5e2}\u{5d1}\u{5d5}\u{5e8}\u{5ea} \u{5dc}\u{5d0}\u{5d9} ".repeat(50),
    String::new(),
  ] {
    for size in [PANE, (480, 260), (480, 120)] {
      let what = Question::Prompt {
        text: text.as_str().into(),
        suggested: text.as_str().into(),
      };
      let asks = PageAsks {
        can_be_hushed: true,
        ..asks(what, &on_press)
      };
      let mut screen = asks_over_a_page(size, &Signal::new(asks));
      screen.settle();
      let name = format!("{:?} in {size:?}", text.chars().take(9).collect::<String>());
      assert!(screen.sticks_out_of("browser-asks").is_empty(), "{name}");
      if size == PANE {
        let (all, main) = (screen.bounds("browser-asks"), screen.bounds("browser-asks-main"));
        assert!(
          all.height <= size.1 as f32 && main.y + main.height <= size.1 as f32,
          "{name}: {all:?}"
        );
      }
      screen.click("browser-asks-lasts");
      // Two presses near each other are a double click.
      screen.wait(Duration::from_secs(1));
      screen.click("browser-asks-main");
      assert_eq!(take(&heard), [(Given::Text(text.clone()), true)], "{name}");
    }
  }
}

#[test]
fn browser_leads_the_keyboard_into_what_a_page_asks_only_when_it_is_told() {
  let (heard, on_press) = hears_answers();
  let first = asks(Question::SignIn, &on_press);
  let now = Signal::new(first.clone());
  let mut screen = asks_over_a_page(PANE, &now);
  screen.click("beside");
  screen.key("Enter");
  screen.key("Esc");
  assert!(take(&heard).is_empty());
  for number in [1, 2] {
    now.set(PageAsks {
      asks_for_focus: number,
      ..first.clone()
    });
    screen.settle();
    assert_eq!(screen.focus().as_deref(), Some("browser-asks-name"), "{number}");
    screen.click("beside");
  }
  assert_eq!(
    screen.focus().as_deref(),
    Some("beside"),
    "the rest of the window works on"
  );

  let at = screen.bounds("browser-asks");
  for (x, y) in [(at.x + 20.0, at.y + 20.0), (4.0, 60.0)] {
    screen.click("beside");
    screen.click_at(x, y, lurq::app::events::MouseButton::Left, 1);
    screen.key("Esc");
    assert_eq!(take(&heard), [(Given::No, false)], "a press anywhere in it leads there");
  }
  screen.click("browser-asks-password");
  screen.write("ferry");
  for key in ["Ctrl+Enter", "Shift+Enter"] {
    screen.key(key);
    assert_eq!(screen.focus().as_deref(), Some("browser-asks-password"), "{key}");
  }
  assert!(take(&heard).is_empty());
  screen.hold("Enter", 5);
  let [(given, false)] = &take(&heard)[..] else {
    panic!("a key that is held answers once")
  };
  assert!(matches!(given, Given::SignIn { name, password } if name.is_empty() && password == "ferry"));
  assert_eq!(format!("{given:?}"), "SignIn", "no log gets the password");
}

fn opened(opens: Opens, on_choose: &Arc<dyn Fn(u64, Option<Chosen>) + Send + Sync>) -> Opened {
  Opened {
    number: 1,
    at: PlaceInPage {
      x: 20.0,
      y: 40.0,
      width: 160.0,
      height: 32.0,
    },
    opens,
    on_choose: on_choose.clone(),
  }
}

fn picker(picks: Picks, value: &str) -> Opens {
  Opens::Picker(Picker {
    picks,
    value: value.to_owned(),
    min: None,
    max: None,
    step: None,
    suggested: [].into(),
    can_be_empty: true,
  })
}

#[test]
fn browser_opens_beside_a_field_what_the_page_has() {
  let harbours = |many: usize| {
    let choice = |number| Choice {
      number,
      label: format!("Harbour {number}").into(),
      group: None,
      can_be: number != 1,
    };
    (0..many).map(choice).collect()
  };
  let menu = Opens::Menu(Arc::new([
    Command::Does {
      number: 7,
      label: "Copy".into(),
      shortcut: "Ctrl C".into(),
      can_be: true,
    },
    Command::Line,
    Command::Does {
      number: 8,
      label: "Paste".into(),
      shortcut: "".into(),
      can_be: false,
    },
  ]));
  let list = |many| Opens::List {
    choices: harbours(many),
    chosen: Some(2),
  };
  let value = |value: &str| Some(Chosen::Value(value.to_owned()));
  type Does = fn(&mut Screen);
  let cases: [(&str, Opens, Does, Option<Chosen>); 11] = [
    (
      "a menu",
      menu.clone(),
      |screen| screen.click_text("Copy"),
      Some(Chosen::Command(7)),
    ),
    ("by keys", menu, |screen| screen.key("Enter"), Some(Chosen::Command(7))),
    (
      "a list",
      list(4),
      |screen| screen.click_text("Harbour 3"),
      Some(Chosen::Choice(3)),
    ),
    (
      "a long list",
      list(500),
      |screen| {
        screen.key("Down");
        screen.key("Enter");
      },
      Some(Chosen::Choice(3)),
    ),
    (
      "a day",
      picker(Picks::Date, "2026-12-25"),
      |screen| screen.click_text("17"),
      value("2026-12-17"),
    ),
    (
      "a week",
      picker(Picks::Week, "2026-W52"),
      |screen| screen.click_text("17"),
      value("2026-W51"),
    ),
    (
      "a month",
      picker(Picks::Month, "2026-12"),
      |screen| screen.click("browser-picker-clear"),
      value(""),
    ),
    (
      "a day with a time",
      picker(Picks::DateTime, "2026-12-24T13:30"),
      |screen| screen.click("browser-picker-done"),
      value("2026-12-24T13:30"),
    ),
    (
      "no time",
      picker(Picks::Time, "13:30"),
      |screen| screen.key("Esc"),
      None,
    ),
    (
      "a time",
      picker(Picks::Time, "13:30"),
      |screen| screen.click("browser-picker-done"),
      value("13:30"),
    ),
    (
      "a color",
      picker(Picks::Color, "#4d6bfe"),
      |screen| screen.key("Esc"),
      value("#4d6bfe"),
    ),
  ];
  for (name, opens, does, chosen) in cases {
    let (heard, tells) = hears();
    let on_choose: Arc<dyn Fn(u64, Option<Chosen>) + Send + Sync> = Arc::new(move |_, chosen| tells(chosen));
    let opened = opened(opens, &on_choose);
    let mut screen = Screen::of((900, 700), move |_| Element::from(opened.clone()));
    screen.settle();
    does(&mut screen);
    screen.settle();
    assert_eq!(take(&heard).first(), Some(&chosen), "{name}: {}", screen.outline());
  }
}

#[test]
fn browser_lets_a_press_go_by_what_a_page_has_open() {
  for opens in [
    Opens::Menu(Arc::new([Command::Does {
      number: 7,
      label: "Copy".into(),
      shortcut: "".into(),
      can_be: true,
    }])),
    picker(Picks::Date, "2026-12-25"),
  ] {
    let (heard, tells) = hears();
    let on_choose: Arc<dyn Fn(u64, Option<Chosen>) + Send + Sync> = Arc::new(move |_, chosen| tells(chosen));
    let opened = opened(opens, &on_choose);
    let mut screen = Screen::of((900, 700), move |_| {
      let beside = Column::new()
        .absolute_position(600.0, 600.0)
        .child(quiet("Beside it").id("beside"));
      let below = Column::new()
        .absolute(0.0, 0.0, ALL, ALL)
        .hit_test(HitTestBehavior::ContentOnly)
        .child(Element::from(opened.clone()));
      Stack::new().size(ALL, ALL).child(beside).child(below).into()
    });
    screen.settle();
    assert_ne!(screen.focus().as_deref(), Some("beside"));
    screen.click("beside");
    assert_eq!(screen.focus().as_deref(), Some("beside"), "one press is enough");
    screen.settle();
    assert_eq!(take(&heard).first(), Some(&None));
  }
}

#[test]
fn browser_asks_what_becomes_of_a_page_that_is_left_behind() {
  let (heard, on_press) = hears();
  let left = LeftBehind {
    project: "ferry-times\u{202e}".into(),
    asks_for_focus: 0,
    on_press,
  };
  let now = Signal::new(left.clone());
  let shown = now.clone();
  let mut screen = Screen::of(PANE, move |_| {
    let left = Element::from(shown.get());
    Stack::new().size(ALL, ALL).child(left).into()
  });
  screen.settle();
  assert_eq!(screen.focus(), None);
  assert!(screen.shows(r"This page still belongs to ferry-times\u{202E}."));
  screen.click("browser-close-left-behind");
  screen.click("browser-keep-left-behind");
  screen.key("Esc");
  assert_eq!(take(&heard), [Answer::Close, Answer::Keep, Answer::Keep]);

  let text = screen.bounds("browser-left-behind");
  screen.click_at(text.x + 20.0, text.y + 20.0, lurq::app::events::MouseButton::Left, 1);
  screen.key("Ctrl+Enter");
  assert!(take(&heard).is_empty());
  screen.key("Enter");
  assert_eq!(take(&heard), [Answer::Keep], "a press anywhere in it leads there");
  now.set(LeftBehind {
    asks_for_focus: 1,
    ..left
  });
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("browser-keep-left-behind"));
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
    (
      At::WaitsForAnswer,
      "waits until you have answered the page",
      "Take over",
    ),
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
