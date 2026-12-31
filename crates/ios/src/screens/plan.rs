use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, ScrollVertical};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::asks::Answers;
use crate::look::{GROUP, MARGIN, Size, wrapped};
use crate::made_up::Entry;
use crate::parts::buttons::prominent;
use crate::parts::menu::{Choosing, ChoosingRow, Offer};
use crate::parts::rows::{INSET, divided};
use crate::parts::sheet::Inside;
use crate::parts::{ALL, field};
use crate::stubs::Stub;

const MENU: f32 = 280.0;
const ROWS: usize = 6;

#[derive(Clone)]
pub struct Planned {
  asks_before_each: Signal<bool>,
  different: Signal<String>,
}

impl Default for Planned {
  fn default() -> Self {
    Self {
      asks_before_each: Signal::new(false),
      different: Signal::new(String::new()),
    }
  }
}

impl Planned {
  pub fn draw(
    &self,
    ctx: &mut Ctx,
    words: &Words,
    (name, why, steps): (&str, &str, &[String]),
    answers: &Answers,
  ) -> Inside {
    let is_writing = ctx.window().safe_area.keyboard > 0.0;
    let mut parts: Vec<Element> = vec![wrapped(name, Size::Title3, Shade::Text).width(ALL).into()];
    if !is_writing {
      parts.push(wrapped(why, Size::Body, Shade::Soft).width(ALL).into());
    }
    let steps = ScrollVertical::new(numbered(steps))
      .id("plan-steps")
      .width(ALL)
      .rounded(GROUP)
      .min_height(0.0)
      .flex_shrink(1.0);
    parts.push(steps.into());
    if !is_writing {
      parts.push(self.edits(ctx, words));
    }
    let different = Different(self.different.clone());
    parts.push(ctx.mount_keyed::<DifferentField>("different", different));
    parts.push(Row::new().flex(1.0).into());
    let start = Starts {
      planned: self.clone(),
      answers: answers.clone(),
    };
    Inside {
      title: words.t("sheets.plan"),
      back: None,
      parts,
      last: ctx.mount_keyed::<StartButton>("start", start),
    }
  }

  fn edits(&self, ctx: &mut Ctx, words: &Words) -> Element {
    let names = [words.t("sheets.edits_allowed"), words.t("sheets.edits_ask")];
    let asks = usize::from(self.asks_before_each.get());
    let picks = self.asks_before_each.clone();
    let mode = words.t("words.mode.write");
    let note = words.t_args("sheets.sets_the_mode", [("mode", &*mode)]);
    let row = Choosing {
      id: "edits",
      symbol: "pencil",
      says: words.t("sheets.edits"),
      value: names[asks].clone(),
      is_wrong: false,
      width: MENU,
      offers: vec![Offer::with(names[0].clone(), note), Offer::plain(names[1].clone())],
      chosen: Some(asks),
      picks: Arc::new(move |number| {
        Stub::PlanEdits.stands_in();
        picks.set(number == 1);
      }),
    };
    divided(Shade::Raised2, INSET, [ctx.mount_keyed::<ChoosingRow>("edits", row)])
  }
}

fn numbered(steps: &[String]) -> Element {
  let rows = steps.iter().enumerate().map(|(number, step)| {
    Row::new()
      .width(ALL)
      .spacing(12.0)
      .child(wrapped(&(number + 1).to_string(), Size::Body, Shade::Soft).min_width(12.0))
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

#[derive(Clone)]
struct Different(Signal<String>);

impl PartialEq for Different {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct DifferentField {
  is_focused: Signal<bool>,
}

impl Component for DifferentField {
  type Props = Different;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_focused: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let text = ctx.props::<Different>().0.clone();
    let hint = Words::of(ctx).t("sheets.different");
    let (focused, left) = (self.is_focused.clone(), self.is_focused.clone());
    let field = field(ctx, "different", text, &hint, Size::Body.wrapped())
      .multiline()
      .rows(1, ROWS)
      .width(ALL)
      .on_focus(move || focused.set(true))
      .on_blur(move || left.set(false));
    let whole = Column::new()
      .width(ALL)
      .flex_shrink(0.0)
      .padding_vertical(15.0)
      .padding_horizontal(MARGIN)
      .rounded(GROUP)
      .child(field);
    match self.is_focused.get() {
      true => whole.background(Shade::Panel).border_inside(1.0, Shade::Focus),
      false => whole.background(Shade::Raised2),
    }
  }
}

#[derive(Clone)]
struct Starts {
  planned: Planned,
  answers: Answers,
}

impl PartialEq for Starts {
  fn eq(&self, other: &Self) -> bool {
    self.planned.different.id() == other.planned.different.id()
  }
}

/// With words in the field it sends the plan back.
struct StartButton;

impl Component for StartButton {
  type Props = Starts;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Starts { planned, answers } = ctx.props::<Starts>().clone();
    let words = Words::of(ctx);
    if planned.different.with(|text| text.trim().is_empty()) {
      return prominent("start", &words.t("sheets.start"), move || {
        let asks = planned.asks_before_each.get_untracked();
        let shown = &answers.shown;
        let mode = if asks { Mode::Read } else { Mode::Write };
        shown.phone.live(&shown.id).mode.set(mode);
        answers.gives(Stub::PlanStart, None);
      });
    }
    prominent("send-back", &words.t("sheets.send_back"), move || {
      let shown = &answers.shown;
      let yours = planned.different.get_untracked().trim().to_owned();
      shown.phone.live(&shown.id).talk.update(|talk| {
        talk.push(Entry::Yours {
          yours,
          pictures: Vec::new(),
          is_unread: false,
        });
      });
      planned.different.set(String::new());
      answers.gives(Stub::PlanDifferent, None);
    })
  }
}
