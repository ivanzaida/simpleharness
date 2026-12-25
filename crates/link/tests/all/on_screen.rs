use std::time::Duration;

use simpleharness_link::on_screen::{Act, Asks, AtWork, LONGEST_GLIDE, Order, Point, Said, glide};
use simpleharness_link::settings::Theme;

const HERE: Point = Point { x: -1200, y: 340 };
const THERE: Point = Point { x: 5119, y: -1 };
const WINDOW: i64 = 0x2F_0A3C;

fn acts() -> Vec<Act> {
  vec![
    Act::Starts { app: "Paint".into() },
    Act::Uses {
      window: WINDOW,
      app: "Parcel \"List\"\n\u{202E}".into(),
    },
    Act::Goes {
      window: WINDOW,
      to: HERE,
    },
    Act::Presses {
      window: WINDOW,
      at: HERE,
      number: u64::MAX,
    },
    Act::Types {
      window: WINDOW,
      at: Some(HERE),
    },
    Act::Types {
      window: WINDOW,
      at: None,
    },
    Act::Scrolls {
      window: WINDOW,
      at: Some(THERE),
    },
    Act::Drags {
      window: WINDOW,
      way: vec![HERE, THERE],
      lasts: Duration::from_millis(730),
    },
    Act::Drags {
      window: i64::MIN,
      way: Vec::new(),
      lasts: Duration::ZERO,
    },
    Act::Rests,
    Act::HasTheMouse(true),
    Act::WaitsForThePerson(false),
  ]
}

fn orders() -> Vec<Order> {
  let mut orders = vec![
    Order::Theme(Theme::Light),
    Order::Begins(AtWork {
      who: 3,
      agent: "Claude Code".into(),
      chat: 12,
      chat_name: "Last CSV row missing".into(),
    }),
    Order::WaitsForTheMouse {
      who: 3,
      has: "Codex".into(),
    },
    Order::Asks { who: 3, what: None },
    Order::Stopped { who: 3 },
    Order::Ends { who: u64::MAX },
  ];
  orders.extend([Asks::Yes, Asks::Question, Asks::Plan].map(|what| Order::Asks {
    who: 3,
    what: Some(what),
  }));
  orders.extend(acts().into_iter().map(|act| Order::Does { who: 3, act }));
  orders
}

fn is_one_line(line: &str) -> bool {
  line.ends_with('\n') && line.lines().count() == 1
}

#[test]
fn on_screen_every_line_survives_the_way_there_and_back() {
  for order in orders() {
    let line = order.line();
    assert!(is_one_line(&line), "{line}");
    assert_eq!(Order::read(line.as_bytes()), Some(order), "{line}");
  }
  for said in [Said::Ready, Said::Alive, Said::Stop { who: u64::MAX }] {
    let line = said.line();
    assert!(is_one_line(&line), "{line}");
    assert_eq!(Said::read(line.as_bytes()), Some(said), "{line}");
  }
}

#[test]
fn on_screen_a_line_that_was_cut_is_none() {
  for order in orders() {
    let line = order.line();
    let line = line.trim_end();
    for (end, _) in line.char_indices() {
      assert_eq!(Order::read(&line.as_bytes()[..end]), None, "{}", &line[..end]);
    }
  }
}

#[test]
fn on_screen_knows_a_line_of_another_version_or_passes_it_over() {
  for line in [
    r#"{"flies": {"who": 3}}"#,
    r#"{"does": {"who": 3, "act": {"flies": {"window": 1}}}}"#,
    r#"{"does": {"who": 3, "act": "flies"}}"#,
    r#"{"theme": "sepia"}"#,
    r#"{"ends": {"who": -1}}"#,
    "",
    "Loading a printer driver",
  ] {
    assert_eq!(Order::read(line.as_bytes()), None, "{line}");
  }
  assert_eq!(Order::read(&[0xFF, 0xFE, b'\n']), None);
  let with_more = r#"{"ends": {"who": 3, "why": "it is done"}}"#;
  assert_eq!(Order::read(with_more.as_bytes()), Some(Order::Ends { who: 3 }));
  assert_eq!(Said::read(br#"{"moved": {"who": 3}}"#), None);
}

#[test]
fn on_screen_a_glide_takes_longer_the_farther_it_goes_and_never_long() {
  let millis = |far: f32| glide((10.0, 10.0), (10.0 + far, 10.0)).as_millis();
  assert_eq!([0.0, 250.0, 500.0, 750.0].map(millis), [0, 150, 200, 250]);
  assert_eq!(glide(HERE.exact(), THERE.exact()), LONGEST_GLIDE);
  assert_eq!(glide((0.0, 0.0), (30.0, 40.0)), glide((30.0, 40.0), (0.0, 0.0)));
}
