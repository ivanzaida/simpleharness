use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::{Column, Row, ScrollVertical};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::chat::{Opened, Shown};
use super::plan::Planned;
use super::questions::Asked;
use crate::look::{Size, wrapped};
use crate::made_up::{Answered, Ask};
use crate::parts::ALL;
use crate::parts::buttons::{prominent, quiet};
use crate::parts::code::{change_card, command_card};
use crate::parts::sheet::{Inside, most, sheet};
use crate::stubs::Stub;

/// The sheet has gone down by then, and what is in it can change unseen.
const UNTIL_THE_NEXT: Duration = Duration::from_millis(600);
/// The three buttons, the head and what is said below the command or the change.
const AROUND: f32 = 420.0;

pub struct AskSheet {
  answers: Answers,
  asked: Asked,
  planned: Planned,
}

impl Component for AskSheet {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let Opened { shown, asks, .. } = ctx.props::<Opened>().clone();
    let given = Signal::new(None);
    let (opens, of, takes) = (asks.clone(), shown.clone(), given.clone());
    let next = ctx.create_timeout(UNTIL_THE_NEXT, move || {
      let (_, chat) = of.chat();
      of.phone.answers(chat, takes.get_untracked());
      takes.set(None);
      if of.phone.now(chat).needs_the_person() {
        opens.set(true);
      }
    });
    Self {
      answers: Answers {
        shown,
        open: asks,
        given,
        next,
      },
      asked: Asked::default(),
      planned: Planned::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let answers = self.answers.clone();
    let (_, chat) = answers.shown.chat();
    let answered = answers.shown.phone.live(&chat.id).answered.get();
    let Some(ask) = chat.asks.get(answered).cloned() else {
      return Element::new();
    };
    let agent = answers.shown.phone.world.agent(&chat.agent).says.clone();
    let (asked, planned) = (self.asked.clone(), self.planned.clone());
    let is_large = matches!(ask, Ask::Plan { .. });
    sheet(ctx, answers.open.clone(), is_large, move |ctx| {
      let words = Words::of(ctx);
      let says = |why: &str| {
        let says = words.t_args("sheets.says", [("agent", &*agent), ("why", why)]);
        wrapped(&says, Size::Subhead, Shade::Soft).width(ALL).into()
      };
      match &ask {
        Ask::Command { command, why } => Inside {
          title: words.t("sheets.command"),
          back: None,
          parts: vec![scrolls(ctx, command_card(command, None)), says(why)],
          last: answers.allows(&words, Stub::AllowCommand),
        },
        Ask::Change { change, why } => Inside {
          title: words.t("sheets.change"),
          back: None,
          parts: vec![scrolls(ctx, change_card(change)), says(why)],
          last: answers.allows(&words, Stub::AllowChange),
        },
        Ask::Questions(questions) => asked.draw(ctx, &words, &agent, questions, &answers),
        Ask::Plan { name, why, steps } => planned.draw(ctx, &words, (name, why, steps), &answers),
      }
    })
  }
}

fn scrolls(ctx: &Ctx, card: Element) -> Element {
  ScrollVertical::new(card)
    .id("asked-middle")
    .width(ALL)
    .max_height(most(ctx, AROUND))
    .into()
}

#[derive(Clone)]
pub struct Answers {
  pub shown: Shown,
  open: Signal<bool>,
  given: Signal<Option<Vec<Answered>>>,
  next: Timeout,
}

impl Answers {
  pub fn with(&self, stub: Stub) -> impl Fn() + Send + Sync + 'static {
    let own = self.clone();
    move || own.gives(stub, None)
  }

  pub fn gives(&self, stub: Stub, answers: Option<Vec<Answered>>) {
    stub.stands_in();
    self.given.set(answers);
    self.open.set(false);
    self.next.restart();
  }

  fn allows(&self, words: &Words, stub: Stub) -> Element {
    let column = Column::new()
      .width(ALL)
      .spacing(10.0)
      .child(prominent("allow-once", &words.t("sheets.allow_once"), self.with(stub)))
      .child(quiet(
        "allow-in-chat",
        &words.t("sheets.allow_in_chat"),
        Shade::Text,
        self.with(stub),
      ))
      .child(quiet(
        "deny",
        &words.t("sheets.deny"),
        Shade::Removed,
        self.with(Stub::Deny),
      ));
    Row::new().width(ALL).child(column).into()
  }
}
