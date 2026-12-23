use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::controls::field;
use simpleharness_ui::name_value::{NameAndValue, Pair, Press, Value, saved};
use simpleharness_ui::signals::set;

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("name_value", "Names and values", draw);

const COLUMN: f32 = 512.0;
const HALF: f32 = 248.0;

fn draw(_: &mut Ctx) -> Element {
  let header = |id, name, typed, value| Begins {
    id,
    pair: Pair::Header,
    name,
    typed,
    value,
    wrong_name: None,
    wrong_value: None,
    is_busy: false,
  };
  let token = "not-a-real-token-at-all";
  let refused = "mcp.sentry.dev refused this value (401 Unauthorized).";
  let long = "The variable TIMETABLES_OF_ALL_HARBOURS needs the variable HARBOUR_OFFICE, which is not set.";
  all([
    component("name_value::NameAndValue")
      .within(
        COLUMN,
        "Locked",
        one(header("locked", "Authorization", token, Value::Locked)),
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
      .within(COLUMN, "Just added", one(header("added-header", "", "", Value::Open)))
      .within(
        COLUMN,
        "Refused by the server",
        one(Begins {
          wrong_value: Some(refused),
          ..header("refused-header", "Authorization", token, Value::Locked)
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
          ..header("tried", "Authorization", token, Value::Locked)
        }),
      ),
    component("name_value::saved").within(
      HALF,
      "A secret that has no name",
      field("Client secret", saved("client-secret", "Client secret", false, || {})),
    ),
  ])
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
      on_press: self.on_press.clone(),
    }
  }
}
