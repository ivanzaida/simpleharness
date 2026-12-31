use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Column, Popup, Row, ScrollVertical};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::phone::{Ask, Waiting, WhenItGoes};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::buttons::round_plain;
use super::menu::{Does, WIDTH, line_between, panel};
use super::{ALL, agent_mark};
use crate::live::{Here, works};
use crate::look::{GROUP, MARGIN, Size, line};

const ROW: f32 = 60.0;
const IN_VIEW: f32 = 3.0;

/// The messages that wait for the end of the turn, above the message box.
pub struct WaitingMessages;

impl Component for WaitingMessages {
  type Props = Here;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let here = ctx.props::<Here>().clone();
    let stands = here.live.stands.get();
    let waiting: Vec<_> = stands
      .waiting
      .iter()
      .filter(|of| of.goes == WhenItGoes::Later)
      .collect();
    if waiting.is_empty() {
      return Element::new();
    }
    let rows = waiting.into_iter().map(|waiting| {
      let row = One {
        here: here.clone(),
        waiting: waiting.clone(),
      };
      ctx.mount_keyed::<WaitingRow>(&waiting.number.to_string(), row)
    });
    let rows = Column::new().width(ALL).with_children(rows.collect::<Vec<_>>());
    Column::new()
      .id("waiting")
      .width(ALL)
      .padding_vertical(4.0)
      .rounded(GROUP)
      .background(Shade::Raised)
      .clip()
      .child(ScrollVertical::new(rows).width(ALL).max_height(ROW * IN_VIEW))
      .into()
  }
}

#[derive(Clone, PartialEq)]
struct One {
  here: Here,
  waiting: Waiting,
}

struct WaitingRow {
  is_open: Signal<bool>,
  row: ElementRef,
}

impl Component for WaitingRow {
  type Props = One;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_open: ctx.signal(false),
      row: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let One { here, waiting } = ctx.props::<One>().clone();
    let words = Words::of(ctx);
    let number = waiting.number;
    let working = here.live.chat.with(|chat| {
      let chat = chat.as_ref().filter(|chat| works(chat.now));
      chat.map(|chat| chat.agent_name.clone())
    });
    let opens = self.is_open.clone();
    let id = format!("waiting-{number}");
    let dots = round_plain(&id, words.t("talk.more"), "ellipsis", 20.0, Shade::Soft, move || {
      opens.set(true);
    });
    let text = if waiting.words.is_empty() {
      words.t_count("talk.pictures", waiting.pictures.len())
    } else {
      waiting.words.as_str().into()
    };
    let when = match &working {
      Some(agent) => words.t_args("talk.when_done", [("agent", &**agent)]),
      None => words.t("talk.waits"),
    };
    let both = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(2.0)
      .child(line(&text, Size::Subhead, Shade::Text).max_lines(1))
      .child(line(&when, Size::Footnote, Shade::Soft).max_lines(1));
    let agent = here.computer.agent_named(&waiting.agent);
    let row = Row::new()
      .ref_element(self.row.clone())
      .width(ALL)
      .height(ROW)
      .padding_left(MARGIN)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .child(agent_mark(ctx, agent, &waiting.agent, 18.0))
      .child(both)
      .child(dots);
    let row = if self.is_open.get() {
      row.background(Shade::Raised2)
    } else {
      row
    };
    let closes = |then: fn(&Here, u64)| {
      let (here, is_open) = (here.clone(), self.is_open.clone());
      move || {
        is_open.set(false);
        then(&here, number);
      }
    };
    // Only the one that works can be steered.
    let steer = working.filter(|agent| *agent == waiting.agent).map(|agent| {
      let steer = Does {
        id: "waiting-steer",
        symbol: "corner-up-left",
        says: &words.t("talk.steer"),
        note: Some(&words.t_args("talk.gets_it", [("agent", &*agent)])),
        shade: Shade::Text,
      };
      steer.does(closes(|here, waiting| {
        let chat = here.live.id;
        here.does(Ask::Steer { chat, waiting });
      }))
    });
    let change = closes(Here::begins_to_change_what_waits);
    let away = closes(|here, waiting| {
      let chat = here.live.id;
      here.does(Ask::DoNotSend { chat, waiting });
    });
    let rows = steer.into_iter().chain(change_or_not_send(&words, change, away));
    let menu = Popup::new(self.row.clone(), panel("waiting-menu", WIDTH, rows))
      .open_signal(self.is_open.clone())
      .placement(Placement::TopEnd)
      .offset(0.0, -4.0);
    Column::new().width(ALL).child(row).child(menu)
  }
}

pub fn change_or_not_send(
  words: &Words,
  change: impl Fn() + Send + Sync + 'static,
  away: impl Fn() + Send + Sync + 'static,
) -> [Element; 3] {
  let row = |id, symbol, says, shade| Does {
    id,
    symbol,
    says,
    note: None,
    shade,
  };
  [
    row("waiting-change", "pencil", &words.t("talk.change"), Shade::Text).does(change),
    line_between(),
    row("waiting-away", "x", &words.t("talk.dont_send"), Shade::Removed).does(away),
  ]
}
