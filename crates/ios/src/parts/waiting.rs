use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Column, Popup, Row, ScrollVertical};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::buttons::round_plain;
use super::menu::{Does, WIDTH, line_between, panel};
use super::{ALL, agent_mark};
use crate::look::{GROUP, MARGIN, Size, line};
use crate::phone::{Changes, Waiting};
use crate::screens::chat::Shown;
use crate::stubs::Stub;

const ROW: f32 = 60.0;
const IN_VIEW: f32 = 3.0;

/// The messages that wait for the end of the turn, above the message box.
pub struct WaitingMessages;

impl Component for WaitingMessages {
  type Props = Shown;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let waiting = shown.phone.live(&shown.id).waiting.get();
    if waiting.is_empty() {
      return Element::new();
    }
    let rows = waiting.into_iter().enumerate().map(|(number, waiting)| {
      let row = One {
        shown: shown.clone(),
        number,
        waiting,
      };
      ctx.mount_keyed::<WaitingRow>(&number.to_string(), row)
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
  shown: Shown,
  number: usize,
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
    let One { shown, number, waiting } = ctx.props::<One>().clone();
    let words = Words::of(ctx);
    let (_, chat) = shown.chat();
    let agent = &shown.phone.world.agent(&chat.agent).name;
    let opens = self.is_open.clone();
    let dots = round_plain(
      &format!("waiting-{number}"),
      words.t("talk.more"),
      "ellipsis",
      20.0,
      Shade::Soft,
      move || opens.set(true),
    );
    let text = if waiting.text.is_empty() {
      words.t_count("talk.pictures", waiting.pictures.len())
    } else {
      waiting.text.as_str().into()
    };
    let both = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(2.0)
      .child(line(&text, Size::Subhead, Shade::Text).max_lines(1))
      .child(line(
        &words.t_args("talk.when_done", [("agent", &**agent)]),
        Size::Footnote,
        Shade::Soft,
      ));
    let row = Row::new()
      .ref_element(self.row.clone())
      .width(ALL)
      .height(ROW)
      .padding_left(MARGIN)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .child(agent_mark(ctx, &waiting.agent, 18.0))
      .child(both)
      .child(dots);
    let row = if self.is_open.get() {
      row.background(Shade::Raised2)
    } else {
      row
    };
    let does = |then: fn(&Shown, usize)| {
      let (shown, is_open) = (shown.clone(), self.is_open.clone());
      move || {
        Stub::Waiting.stands_in();
        is_open.set(false);
        then(&shown, number);
      }
    };
    let gets_it = words.t_args("talk.gets_it", [("agent", &**agent)]);
    let steer = Does {
      id: "waiting-steer",
      symbol: "corner-up-left",
      says: &words.t("talk.steer"),
      note: Some(&gets_it),
      shade: Shade::Text,
    };
    // Only the one that works can be steered.
    let steer = (waiting.agent == chat.agent).then(|| {
      steer.does(does(|shown, number| {
        shown.phone.live(&shown.id).steers(number);
      }))
    });
    let change = does(|shown, number| {
      shown.phone.live(&shown.id).begins_to_change(Changes::Waiting(number));
    });
    let away = does(|shown, number| {
      shown.phone.live(&shown.id).leaves_out(number);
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
