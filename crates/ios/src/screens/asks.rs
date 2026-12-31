use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::{Button, Column, Row, ScrollHorizontal};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::chat::Shown;
use crate::look::{BUBBLE, GROUP, MARGIN, PRESSED, ROW, Size, line, symbol, wrapped};
use crate::made_up::{Agent, Ask, Choice, Kind, Line};
use crate::parts::buttons::{prominent, quiet};
use crate::parts::rows::{ListRow, group};
use crate::parts::sheet::sheet;
use crate::parts::{ALL, divider, field};
use crate::stubs::Stub;

/// The sheet has gone down by then, and what is in it can change unseen.
const UNTIL_THE_NEXT: Duration = Duration::from_millis(600);

pub struct AskSheet {
  open: Signal<bool>,
  picked: Signal<usize>,
  different: Signal<String>,
  next: Timeout,
}

impl Component for AskSheet {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let shown = ctx.props::<Shown>().clone();
    let asks = shown.chat().1.asks.len();
    let live = shown.phone.live(&shown.id);
    let is_asked = live.works.get_untracked() && live.answered.get_untracked() < asks;
    let open = Signal::new(is_asked);
    let (opens, of) = (open.clone(), shown.clone());
    let next = ctx.create_timeout(UNTIL_THE_NEXT, move || {
      let answered = &of.phone.live(&of.id).answered;
      answered.update(|answered| *answered += 1);
      if answered.get_untracked() < asks {
        opens.set(true);
      }
    });
    Self {
      open,
      picked: Signal::new(0),
      different: Signal::new(String::new()),
      next,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let (_, chat) = shown.chat();
    let answered = shown.phone.live(&shown.id).answered.get();
    let Some(ask) = chat.asks.get(answered).cloned() else {
      return Element::new();
    };
    let inside = Inside {
      agent: chat.agent.clone(),
      picked: self.picked.clone(),
      different: self.different.clone(),
      answers: Answers {
        open: self.open.clone(),
        next: self.next.clone(),
      },
    };
    let (is_plan, titled, says) = (matches!(ask, Ask::Plan { .. }), ask.clone(), chat.agent.says.clone());
    let title = move |ctx: &mut Ctx| {
      let words = Words::of(ctx);
      match &titled {
        Ask::Command { .. } => words.t("sheets.command"),
        Ask::Change { .. } => words.t("sheets.change"),
        Ask::Question { .. } => words.t_args("sheets.asks", [("agent", &*says)]),
        Ask::Plan { .. } => words.t("sheets.plan"),
      }
    };
    sheet(ctx, self.open.clone(), is_plan, title, move |ctx| {
      inside.draw(ctx, &ask)
    })
  }
}

#[derive(Clone)]
struct Answers {
  open: Signal<bool>,
  next: Timeout,
}

impl Answers {
  fn with(&self, stub: Stub) -> impl Fn() + Send + Sync + 'static {
    let own = self.clone();
    move || {
      stub.stands_in();
      own.open.set(false);
      own.next.restart();
    }
  }
}

struct Inside {
  agent: Agent,
  picked: Signal<usize>,
  different: Signal<String>,
  answers: Answers,
}

impl Inside {
  fn draw(&self, ctx: &mut Ctx, ask: &Ask) -> (Vec<Element>, Element) {
    let words = Words::of(ctx);
    match ask {
      Ask::Command { command, why } => {
        let command = Column::new()
          .width(ALL)
          .padding(14.0)
          .rounded(BUBBLE)
          .background(Shade::Frame)
          .child(wrapped(command, Size::Command, Shade::Text).width(ALL));
        let parts = vec![command.into(), self.says(&words, why)];
        (parts, self.allows(&words, Stub::AllowCommand))
      }
      Ask::Change {
        file,
        added,
        removed,
        why,
        lines,
      } => {
        let parts = vec![change(file, *added, *removed, lines), self.says(&words, why)];
        (parts, self.allows(&words, Stub::AllowChange))
      }
      Ask::Question { question, choices } => {
        let parts = vec![
          wrapped(question, Size::Title3, Shade::Text).width(ALL).into(),
          self.choices(choices),
        ];
        let skip = quiet(
          "skip",
          &words.t("sheets.skip"),
          Shade::Text,
          self.answers.with(Stub::Answer),
        );
        let answer = prominent("answer", &words.t("sheets.answer"), self.answers.with(Stub::Answer));
        let both = [skip, answer].map(|button| Column::new().flex(1.0).child(button));
        (parts, Row::new().width(ALL).spacing(12.0).with_children(both).into())
      }
      Ask::Plan { name, why, steps } => {
        let edits = ListRow {
          id: "edits",
          symbol: "pencil",
          says: &words.t("sheets.edits"),
          value: Some(&words.t("sheets.edits_allowed")),
          ends_with: Some("chevrons-up-down"),
          shade: Shade::Text,
        };
        let parts = vec![
          wrapped(name, Size::Title3, Shade::Text).width(ALL).into(),
          wrapped(why, Size::Body, Shade::Soft).width(ALL).into(),
          numbered(steps),
          group(Shade::Raised2, [edits.row(|| Stub::PlanEdits.stands_in())]),
          self.differently(ctx, &words),
        ];
        let start = prominent("start", &words.t("sheets.start"), self.answers.with(Stub::PlanStart));
        (parts, start)
      }
    }
  }

  fn says(&self, words: &Words, why: &str) -> Element {
    let says = words.t_args("sheets.says", [("agent", &*self.agent.says), ("why", why)]);
    wrapped(&says, Size::Subhead, Shade::Soft).width(ALL).into()
  }

  fn allows(&self, words: &Words, stub: Stub) -> Element {
    Column::new()
      .width(ALL)
      .spacing(10.0)
      .child(prominent(
        "allow-once",
        &words.t("sheets.allow_once"),
        self.answers.with(stub),
      ))
      .child(quiet(
        "allow-in-chat",
        &words.t("sheets.allow_in_chat"),
        Shade::Text,
        self.answers.with(stub),
      ))
      .child(quiet(
        "deny",
        &words.t("sheets.deny"),
        Shade::Removed,
        self.answers.with(Stub::Deny),
      ))
      .into()
  }

  fn choices(&self, choices: &[Choice]) -> Element {
    let now = self.picked.get();
    let last = choices.len().saturating_sub(1);
    let rows = choices.iter().enumerate().flat_map(|(number, choice)| {
      let picked = self.picked.clone();
      let line_above = (number > 0).then(|| divider(Shade::Edge, MARGIN, MARGIN));
      let both = Column::new()
        .flex(1.0)
        .min_width(0.0)
        .spacing(2.0)
        .child(wrapped(&choice.says, Size::Body, Shade::Text))
        .child(wrapped(&choice.note, Size::Subhead, Shade::Soft));
      let tick = (number == now).then(|| Element::from(symbol("check").size(20.0).color(Shade::Text)));
      let row = Button::empty()
        .id(format!("choice-{number}"))
        .width(ALL)
        .padding_horizontal(MARGIN)
        .padding_vertical(14.0)
        .spacing(12.0)
        .align_items(Alignment::Center)
        .active(|style| style.opacity(PRESSED))
        .child(both)
        .with_children(tick)
        .on_click(move |_| {
          if number == last {
            Stub::OwnWords.stands_in();
          }
          picked.set(number);
        });
      line_above.into_iter().chain([row.into()])
    });
    group(Shade::Raised2, rows.collect::<Vec<_>>())
  }

  fn differently(&self, ctx: &Ctx, words: &Words) -> Element {
    let hint = words.t("sheets.different");
    let field = field(ctx, "different", self.different.clone(), &hint, Size::Body)
      .single_line()
      .on_input(|_| Stub::PlanDifferent.stands_in())
      .width(ALL);
    Row::new()
      .width(ALL)
      .height(ROW)
      .padding_horizontal(MARGIN)
      .align_items(Alignment::Center)
      .rounded(GROUP)
      .background(Shade::Raised2)
      .child(field)
      .into()
  }
}

fn numbered(steps: &[String]) -> Element {
  let rows = steps.iter().enumerate().map(|(number, step)| {
    Row::new()
      .width(ALL)
      .spacing(12.0)
      .child(wrapped(&(number + 1).to_string(), Size::Body, Shade::Soft).width(12.0))
      .child(wrapped(step, Size::Body, Shade::Text).flex(1.0).min_width(0.0))
  });
  Column::new()
    .width(ALL)
    .padding(MARGIN)
    .spacing(14.0)
    .rounded(GROUP)
    .background(Shade::Raised2)
    .with_children(rows)
    .into()
}

fn change(file: &str, added: usize, removed: usize, lines: &[Line]) -> Element {
  let head = Row::new()
    .width(ALL)
    .padding_horizontal(14.0)
    .padding_vertical(12.0)
    .spacing(8.0)
    .child(
      line(file, Size::Subhead, Shade::Text)
        .max_lines(1)
        .flex(1.0)
        .min_width(0.0),
    )
    .child(line(&format!("+{added}"), Size::Subhead, Shade::Added))
    .child(line(&format!("−{removed}"), Size::Subhead, Shade::Removed));
  let rows = lines.iter().map(|of| {
    let (sign, ground) = match of.kind {
      Kind::Same => (' ', Shade::Frame),
      Kind::Added => ('+', Shade::AddedGround),
      Kind::Removed => ('−', Shade::RemovedGround),
    };
    Row::new()
      .padding_horizontal(14.0)
      .padding_vertical(1.0)
      .spacing(12.0)
      .background(ground)
      .child(wrapped(&of.number.to_string(), Size::Code, Shade::Soft).max_lines(1))
      .child(wrapped(&format!("{sign}{}", of.code), Size::Code, Shade::Text).max_lines(1))
  });
  let rows = Column::new().align_items(Alignment::Stretch).with_children(rows);
  Column::new()
    .width(ALL)
    .padding_bottom(10.0)
    .rounded(BUBBLE)
    .background(Shade::Frame)
    .clip()
    .child(head)
    .child(ScrollHorizontal::new(rows).fill_width(true).id("diff").width(ALL))
    .into()
}
