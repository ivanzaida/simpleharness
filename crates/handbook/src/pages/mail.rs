use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::mail::{Asks, AsksYou, Press, message};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("mail", "Messages between agents", draw);

const COLUMN: f32 = 720.0;
const NARROWEST: f32 = 320.0;

const SHORT: &str = "The winter files have a second line of headings. Does the reader skip it, or do you want me to?";
const BRIEF: &str = "Read the winter timetable. Its files are in timetables/2026-12-23/winter, have a second line of headings \
                     and times past midnight, such as 24:10.\n\nWrite tests with three of these files, and leave the reader of \
                     the summer files as it is.";
const STOPPED: &str = "The runner, which does the work, has stopped.";

fn draw(_: &mut Ctx) -> Element {
  all([messages(), questions()])
}

fn messages() -> Shown {
  let long: String = (1..=30)
    .map(|line| format!("{line}. A line of the message.\n"))
    .collect();
  let shown = |id, says| message(id, "Wrote to Winter timetable", says);
  component("mail::message")
    .within(COLUMN, "Below the step that has written it", shown("mail-short", SHORT))
    .within(COLUMN, "Longer than there is room", shown("mail-long", &long))
    .within(NARROWEST, "With the least room", shown("mail-narrow", BRIEF))
}

fn questions() -> Shown {
  let goes_on = |with: &str| Asks::GoesOn { with: with.into() };
  let new_chat = |name: &str, brief: &str| Asks::NewChat {
    name: name.into(),
    brief: brief.into(),
    with: ["Claude Code", "Work", "Changes files"].map(Arc::from).into(),
  };
  let begins = |id, asks| Begins {
    id,
    asks,
    can_be_answered: true,
    answering: None,
    refused: None,
  };
  let winter = "Winter timetable";
  component("mail::AsksYou")
    .within(
      COLUMN,
      "Two chats have written ten messages without you",
      tried(begins("goes-on", goes_on(winter))),
    )
    .within(
      COLUMN,
      "An agent suggests a chat",
      tried(begins("new-chat", new_chat(winter, BRIEF))),
    )
    .within(
      COLUMN,
      "Without a runner, which takes no answer",
      tried(Begins {
        can_be_answered: false,
        ..begins("away", new_chat(winter, SHORT))
      }),
    )
    .within(
      COLUMN,
      "The answer is on its way",
      tried(Begins {
        answering: Some(Press::Yes),
        ..begins("starts", new_chat(winter, SHORT))
      }),
    )
    .within(
      COLUMN,
      "The answer did not reach the runner",
      tried(Begins {
        refused: Some(STOPPED),
        ..begins("refused", goes_on(winter))
      }),
    )
    .within(
      NARROWEST,
      "With the least room",
      tried(begins(
        "narrow",
        new_chat("Read the winter timetable and write its tests", BRIEF),
      )),
    )
}

fn tried(begins: Begins) -> Element {
  Element::component_keyed::<Tried>(begins.id, begins)
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  asks: Asks,
  can_be_answered: bool,
  answering: Option<Press>,
  refused: Option<&'static str>,
}

struct Tried {
  answering: Signal<Option<Press>>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Tried {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let answering = ctx.props::<Begins>().answering;
    let answering = ctx.signal(answering);
    let answers = answering.clone();
    Self {
      answering,
      on_press: Arc::new(move |press| answers.set(Some(press))),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let begins = ctx.props::<Begins>().clone();
    AsksYou {
      id: format!("asks-{}", begins.id).into(),
      asks: begins.asks,
      can_be_answered: begins.can_be_answered,
      answering: self.answering.get(),
      refused: begins.refused.map(Arc::from),
      on_press: self.on_press.clone(),
    }
  }
}
