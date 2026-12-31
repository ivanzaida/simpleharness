use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_ui::mail::{Asks, AsksYou, Became, Leads, Message, Name, Press, Pressed, Writer, brief};
use simpleharness_ui::woken::{Tells, Untold, Why};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("mail", "Messages between agents", draw);

const COLUMN: f32 = 720.0;
const NARROWEST: f32 = 320.0;

const SHORT: &str = "The winter files have a second line of headings. Does the reader skip it, or do you want me to?";
const BRIEF: &str = "Read the winter timetable. Its files are in timetables/2026-12-23/winter, have a second line of headings \
                     and times past midnight, such as 24:10.\n\nWrite tests with three of these files, and leave the reader of \
                     the summer files as it is.";
const LONG: &str = "Thank you, that is a good list. I compared it with the code and with the files of last winter.\n\nI agree on: one \
                    row for each pier, the time beside the pier, and no change to the names of the columns.\n\nI don’t agree on: \
                    parse_row returning a list. Three callers take the first pier only, and none of them looks further.\n\nSo I \
                    would add a second function beside it.\n\nIt gives all piers of a row, in the order of the file.";
const LONG_NAME: &str = "Read the winter timetable with its second line of headings and times past midnight";
const STOPPED: &str = "The runner, which does the work, has stopped.";

fn draw(_: &mut Ctx) -> Element {
  all([messages(), questions(), briefs()])
}

fn briefs() -> Shown {
  component("mail::brief").within(
    COLUMN,
    "Below the step that has begun a chat",
    brief("mail-brief", "Started Winter timetable", BRIEF),
  )
}

fn messages() -> Shown {
  let there = |says: &str| Name {
    says: says.into(),
    leads: Leads::There,
  };
  let here = |says: &str| Name {
    leads: Leads::Here,
    ..there(says)
  };
  let gone = |says: &str| Name {
    leads: Leads::Nowhere,
    ..there(says)
  };
  let became = |says: &str, is_a_fault| {
    Some(Became {
      says: says.into(),
      is_a_fault,
    })
  };
  let wrote = |id, to| Written {
    id,
    from: None,
    to,
    says: SHORT,
    became: None,
    why: None,
  };
  let from = |id, agent: &str, place, to: &str| Written {
    to: Name {
      says: to.into(),
      ..Name::clone(&place)
    },
    from: Some(Writer {
      agent: agent.into(),
      place,
    }),
    ..wrote(id, here(to))
  };
  let limit = "Not delivered. The Codex account Work is at its limit until 20:00.";
  let stopped = || {
    Some(Why::NotTold {
      why: None,
      other_account: None,
    })
  };
  let winter = "Winter timetable parser";
  let states = [
    ("To another chat", wrote("to-chat", there(winter))),
    (
      "It has not been read yet",
      Written {
        became: became("Not read yet", false),
        ..wrote("to-helper", there("tests"))
      },
    ),
    (
      "It was not delivered",
      Written {
        became: became(limit, true),
        ..wrote("not-delivered", there(winter))
      },
    ),
    (
      "Stopped by the person",
      Written {
        became: became("The helper was stopped before it read this.", false),
        ..wrote("stopped", there("tests"))
      },
    ),
    ("To a chat that is gone or archived", wrote("to-gone", gone(winter))),
    (
      "From another chat",
      from("from-chat", "Codex", there(winter), "Platform changes"),
    ),
    (
      "From a chat that is gone or archived",
      from("from-gone", "Codex", gone(winter), "Platform changes"),
    ),
    (
      "From before it was known who writes",
      from("from-before", "", there(winter), "Platform changes"),
    ),
    (
      "From a helper",
      from("from-helper", "DeepSeek", there("tests"), "Claude Code"),
    ),
    (
      "Longer than eight lines",
      Written {
        says: LONG,
        ..from("long", "Codex", there(winter), "Platform changes")
      },
    ),
    (
      "Written after Stop",
      Written {
        why: stopped(),
        ..from("untold", "Codex", there(winter), "Platform changes")
      },
    ),
    ("With a long name", wrote("long-name", there(LONG_NAME))),
    (
      "It writes a name itself",
      Written {
        says: "Ask @tests, or wait.\n\n@Claude Code Opus 5.6",
        ..wrote("pretends", there(winter))
      },
    ),
  ];
  let shown = states
    .into_iter()
    .fold(component("mail::Message"), |shown, (word, written)| {
      shown.within(COLUMN, word, written.element())
    });
  let narrow = Written {
    says: LONG,
    became: became(limit, true),
    why: stopped(),
    ..from("narrow", "Codex", there(LONG_NAME), LONG_NAME)
  };
  shown.within(NARROWEST, "With the least room", narrow.element())
}

#[derive(Clone, PartialEq)]
struct Written {
  id: &'static str,
  from: Option<Writer>,
  to: Name,
  says: &'static str,
  became: Option<Became>,
  why: Option<Why>,
}

impl Written {
  fn element(self) -> Element {
    Element::component_keyed::<Read>(self.id, self)
  }
}

struct Read {
  is_open: Signal<bool>,
  is_told: Signal<bool>,
  button: ElementRef,
  on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl Component for Read {
  type Props = Written;

  fn create(ctx: &mut Ctx) -> Self {
    let (is_open, is_told) = (ctx.signal(false), ctx.signal(false));
    let on_press = {
      let (is_open, is_told) = (is_open.clone(), is_told.clone());
      Arc::new(move |press| match press {
        Pressed::Folds => is_open.update(|is_open| *is_open = !*is_open),
        Pressed::Tells => is_told.set(true),
        Pressed::To | Pressed::Writer => {}
      })
    };
    Self {
      is_open,
      is_told,
      button: ElementRef::new(),
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let written = ctx.props::<Written>().clone();
    let why = written.why.filter(|_| !self.is_told.get());
    Message {
      id: format!("message-{}", written.id).into(),
      from: written.from,
      to: written.to,
      says: written.says.into(),
      became: written.became,
      untold: why.map(|why| Untold {
        agent: "Claude Code".to_owned(),
        why,
        tells: Tells::AtAPress,
        button: self.button.clone(),
      }),
      is_open: self.is_open.get(),
      on_press: self.on_press.clone(),
    }
  }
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
