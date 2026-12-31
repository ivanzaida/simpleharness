use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_ui::controls::{CODE, field};
use simpleharness_ui::name_value::{NameAndValue, Pair, Pairs, Press, Secret, Value, line, more};
use simpleharness_ui::signals::set;

use crate::pages::Page;
use crate::show::{Shown, all, component, keeps};

pub const PAGE: Page = Page::of("name_value", "Names and values", draw);

const COLUMN: f32 = 512.0;
const HALF: f32 = 248.0;

const TOKEN: &str = "not-a-real-token-at-all";

fn draw(_: &mut Ctx) -> Element {
  all([pairs(), lists(), secrets(), lines(), options()])
}

fn header(id: &'static str, name: &'static str, typed: &'static str, value: Value) -> Begins {
  Begins {
    id,
    pair: Pair::Header,
    name,
    typed,
    value,
    wrong_name: None,
    wrong_value: None,
    is_busy: false,
  }
}

fn pairs() -> Shown {
  let refused = "mcp.sentry.dev refused this value (401 Unauthorized).";
  let long = "The variable TIMETABLES_OF_ALL_HARBOURS needs the variable HARBOUR_OFFICE, which is not set.";
  component("name_value::NameAndValue")
    .within(
      COLUMN,
      "Locked",
      one(header("locked", "Authorization", TOKEN, Value::Locked)),
    )
    .within(
      COLUMN,
      "Open",
      one(header("open", "X-Sentry-Org", "ferry-times", Value::Open)),
    )
    .within(
      COLUMN,
      "Saved, of a server on this computer",
      one(Begins {
        pair: Pair::Variable,
        ..header("saved", "DATABASE_URI", "", Value::Saved)
      }),
    )
    .within(
      COLUMN,
      "Saved for another address",
      one(Begins {
        wrong_value: Some("Type it again: it was saved for mcp.sentry.dev."),
        ..header("moved-header", "Authorization", "", Value::Saved)
      }),
    )
    .within(COLUMN, "Just added", one(header("added-header", "", "", Value::Open)))
    .within(
      COLUMN,
      "Refused by the server",
      one(Begins {
        wrong_value: Some(refused),
        ..header("refused-header", "Authorization", TOKEN, Value::Locked)
      }),
    )
    .within(
      COLUMN,
      "Both are wrong",
      one(Begins {
        pair: Pair::Variable,
        wrong_name: Some("A name has no spaces."),
        wrong_value: Some(long),
        ..header(
          "wrong",
          "TIMETABLES OF ALL HARBOURS",
          "${HARBOUR_OFFICE}/timetables/${TIMETABLES_OF_ALL_HARBOURS}",
          Value::Open,
        )
      }),
    )
    .within(
      COLUMN,
      "While the server is tried nothing can be changed",
      one(Begins {
        is_busy: true,
        ..header("tried", "Authorization", TOKEN, Value::Locked)
      }),
    )
}

fn lists() -> Shown {
  let list = |id: &'static str, pairs: Vec<Begins>, is_busy| Pairs {
    id: id.into(),
    label: "Headers".into(),
    add: "Add header".into(),
    note:
      "The lock keeps a value in Windows Credential Manager: it’s never shown again, only replaced. ${NAME} reads an \
           environment variable."
        .into(),
    pairs: pairs
      .into_iter()
      .map(|begins| (begins.id.into(), one(Begins { is_busy, ..begins })))
      .collect(),
    is_busy,
    adds: ElementRef::new(),
    on_add: Arc::new(|| {}),
  };
  component("name_value::Pairs")
    .within(
      COLUMN,
      "With two of them",
      list(
        "headers",
        vec![
          header("first-of-two", "Authorization", TOKEN, Value::Locked),
          header("second-of-two", "X-Sentry-Org", "ferry-times", Value::Open),
        ],
        false,
      ),
    )
    .within(COLUMN, "With none", list("no-headers", Vec::new(), false))
    .within(
      COLUMN,
      "While the server is tried",
      list(
        "tried-headers",
        vec![header("one-of-the-tried", "Authorization", TOKEN, Value::Locked)],
        true,
      ),
    )
}

fn lines() -> Shown {
  let address = |is_busy| {
    keeps(
      "https://mcp.sentry.dev/mcp".to_owned(),
      match is_busy {
        true => |_, text| field("Address", line("Address", text, true).state(CODE, true)).into(),
        false => |_, text| field("Address", line("Address", text, false).state(CODE, true)).into(),
      },
    )
  };
  component("name_value::line")
    .within(COLUMN, "At rest", address(false))
    .within(COLUMN, "While the server is tried it looks the same", address(true))
}

fn options() -> Shown {
  component("name_value::more")
    .within(
      COLUMN,
      "At rest",
      keeps(false, |_, is_open| {
        let (shown, opens) = (is_open.get(), is_open.clone());
        more("more", "More options", "sign-in, time limit", shown, move || {
          opens.set(!shown)
        })
      }),
    )
    .within(
      COLUMN,
      "Open",
      more("open-more", "More options", "time limit", true, || {}),
    )
}

fn secrets() -> Shown {
  let secret = |id, typed, is_saved| Alone {
    id,
    typed,
    is_saved,
    wrong: None,
    is_busy: false,
  };
  component("name_value::Secret")
    .within(HALF, "Saved", alone(secret("client-secret", "", true)))
    .within(HALF, "Typed", alone(secret("typed-secret", TOKEN, false)))
    .within(
      HALF,
      "Saved for another address",
      alone(Alone {
        wrong: Some("Type it again: it was saved for mcp.sentry.dev."),
        ..secret("moved-secret", "", true)
      }),
    )
    .within(
      HALF,
      "Refused by the server",
      alone(Alone {
        wrong: Some("mcp.sentry.dev doesn’t know this client ID with this secret."),
        ..secret("refused-secret", TOKEN, false)
      }),
    )
    .within(
      HALF,
      "Saved, while the server is tried",
      alone(Alone {
        is_busy: true,
        ..secret("tried-secret", "", true)
      }),
    )
}

fn one(begins: Begins) -> Element {
  Element::component_keyed::<Kept>(begins.id, begins)
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  pair: Pair,
  name: &'static str,
  typed: &'static str,
  value: Value,
  wrong_name: Option<&'static str>,
  wrong_value: Option<&'static str>,
  is_busy: bool,
}

struct Kept {
  name: Signal<String>,
  typed: Signal<String>,
  value: Signal<Value>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Kept {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Begins>().clone();
    let name = Signal::new(begins.name.to_owned());
    let typed = Signal::new(begins.typed.to_owned());
    let value = ctx.signal(begins.value);
    let on_press = {
      let (name, typed, value) = (name.clone(), typed.clone(), value.clone());
      Arc::new(move |press| match press {
        Press::Lock | Press::Replace => set(&value, Value::Locked),
        Press::Unlock => set(&value, Value::Open),
        Press::Remove => {
          name.set(String::new());
          typed.set(String::new());
          set(&value, Value::Open);
        }
      })
    };
    Self {
      name,
      typed,
      value,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let begins = ctx.props::<Begins>().clone();
    NameAndValue {
      id: begins.id.into(),
      pair: begins.pair,
      name: self.name.clone(),
      typed: self.typed.clone(),
      value: self.value.get(),
      wrong_name: begins.wrong_name.map(str::to_owned),
      wrong_value: begins.wrong_value.map(str::to_owned),
      is_busy: begins.is_busy,
      takes_focus: false,
      times_led_to_value: 0,
      removes: ElementRef::new(),
      on_press: self.on_press.clone(),
    }
  }
}

fn alone(begins: Alone) -> Element {
  Element::component_keyed::<KeptAlone>(begins.id, begins)
}

#[derive(Clone, PartialEq)]
struct Alone {
  id: &'static str,
  typed: &'static str,
  is_saved: bool,
  wrong: Option<&'static str>,
  is_busy: bool,
}

struct KeptAlone {
  typed: Signal<String>,
  is_saved: Signal<bool>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for KeptAlone {
  type Props = Alone;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Alone>().clone();
    let is_saved = ctx.signal(begins.is_saved);
    let replaced = is_saved.clone();
    Self {
      typed: Signal::new(begins.typed.to_owned()),
      is_saved,
      on_press: Arc::new(move |_| set(&replaced, false)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let begins = ctx.props::<Alone>().clone();
    Secret {
      id: begins.id.into(),
      label: "Client secret".into(),
      typed: self.typed.clone(),
      is_saved: self.is_saved.get(),
      wrong: begins.wrong.map(str::to_owned),
      is_busy: begins.is_busy,
      on_press: self.on_press.clone(),
    }
  }
}
