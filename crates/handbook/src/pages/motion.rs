use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Stack, Text};
use lurq::core::{ElementRect, ElementRef, Signal};
use lurq::layout::StackAlignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::motion::{
  self, DrawnUntil, FOLDS, GOES, LINE_GROWS, LONGEST, OPENS, PASSES_OVER, Shift, TAKES_A_PLACE, come_and_go,
  comes_behind, fades_away, fades_in_place, folds_away, glides, grows, reaches, room_above, room_beside, slides_over,
  takes_a_place, unfolds,
};
use simpleharness_ui::step::{Opens, State, step};
use simpleharness_ui::theme::{Radius, Shade, Space, Type, height};

use crate::pages::Page;
use crate::show::{Shown, all, component, group};

pub const PAGE: Page = Page::of("motion", "Motion", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const COLUMN: f32 = 480.0;
const NAME: f32 = 280.0;
const HIGH: f32 = 96.0;
const LINE: f32 = height::LINE;

const TIMES: [(&str, Duration); 7] = [
  ("Goes, or answers the pointer", GOES),
  ("A text grows by a line", LINE_GROWS),
  ("Words pass over into others", PASSES_OVER),
  ("Folds", FOLDS),
  ("Opens", OPENS),
  ("Takes another place, or is large", TAKES_A_PLACE),
  ("The longest of all", LONGEST),
];

fn draw(ctx: &mut Ctx) -> Element {
  let times = TIMES.map(|(what, time)| {
    Row::new()
      .spacing(Space::Md)
      .child(Text::new(what).variant(Type::Label).width(NAME))
      .child(Text::new(&format!("{} ms", time.as_millis())).variant(Type::Code))
  });
  let of = |shows| Shows(shows);
  let parts = [
    component("motion::unfolds")
      .within(
        COLUMN,
        "It opens and folds, and what is below goes with it",
        ctx.mount_keyed::<Tried>("unfolds", of(Part::Unfolds)),
      )
      .within(
        COLUMN,
        "A list shows more, and its first rows stay",
        ctx.mount_keyed::<Tried>("below", of(Part::Below)),
      )
      .within(
        COLUMN,
        "A step opens with it",
        ctx.mount_keyed::<Tried>("step", of(Part::Step)),
      ),
    part(
      ctx,
      "motion::come_and_go",
      "A row that comes opens, one that goes folds",
      Part::Rows,
    ),
    component("motion::grows")
      .within(
        COLUMN,
        "It is as high as its text",
        ctx.mount_keyed::<Tried>("motion::grows", of(Part::Grows)),
      )
      .within(
        COLUMN,
        "What is large comes from nothing, as a plan does",
        ctx.mount_keyed::<Tried>("comes", of(Part::Comes)),
      ),
    part(
      ctx,
      "motion::room_above",
      "A distance that changes with what opens",
      Part::Above,
    ),
    part(ctx, "motion::room_beside", "The same to the side", Part::Beside),
    part(ctx, "motion::folds_away", "What is gone folds away once", Part::Away),
    component("motion::slides_over").within(
      COLUMN,
      "It comes over what is there, and moves nothing",
      ctx.mount_keyed::<Over>("slides-over", ()),
    ),
    part(
      ctx,
      "motion::fades_in_place",
      "What is gone fades over what comes in its place",
      Part::InPlace,
    ),
    part(
      ctx,
      "motion::takes_a_place",
      "Two lines change their places, as chats do in the sidebar",
      Part::Places,
    ),
    part(
      ctx,
      "motion::reaches",
      "A list shows more, and then less",
      Part::Reaches,
    ),
    part(
      ctx,
      "motion::glides",
      "On another page it glides from where it stood on the one before",
      Part::Glides,
    ),
    part(
      ctx,
      "motion::comes_behind",
      "What stands on that page comes as it makes way",
      Part::Behind,
    ),
    part(
      ctx,
      "motion::fades_away",
      "What stood on the one before goes, and takes no room",
      Part::Fades,
    ),
  ];
  Column::new()
    .width(ALL)
    .spacing(Space::Section)
    .child(group("How long it takes", times))
    .child(all(parts))
    .into()
}

fn part(ctx: &mut Ctx, name: &'static str, word: &str, shows: Part) -> Shown {
  component(name).within(COLUMN, word, ctx.mount_keyed::<Tried>(name, Shows(shows)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
  Unfolds,
  Below,
  Step,
  Rows,
  Grows,
  Comes,
  Above,
  Beside,
  Away,
  InPlace,
  Places,
  Reaches,
  Glides,
  Behind,
  Fades,
}

#[derive(Clone, PartialEq)]
struct Shows(Part);

struct Tried {
  is_on: Signal<bool>,
  times: Signal<u64>,
  are_all_there: Signal<bool>,
  on_there: Arc<dyn Fn() + Send + Sync>,
  sheet: ElementRef,
  stood: Arc<Mutex<(f32, f32)>>,
}

fn line(says: &str) -> Element {
  Row::new()
    .height(LINE)
    .child(Text::new(says).variant(Type::Label))
    .into()
}

fn sheet(says: &str, high: f32) -> Element {
  Column::new()
    .width(ALL)
    .min_height(high)
    .padding(Space::Md)
    .rounded(Radius::Md)
    .background(Shade::Raised)
    .child(Text::new(says).variant(Type::Label.wrapped()))
    .into()
}

impl Component for Tried {
  type Props = Shows;

  fn create(ctx: &mut Ctx) -> Self {
    let are_all_there = ctx.signal(false);
    Self {
      is_on: ctx.signal(false),
      times: ctx.signal(0),
      on_there: {
        let all = are_all_there.clone();
        Arc::new(move || all.set(false))
      },
      are_all_there,
      sheet: ElementRef::new(),
      stood: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (Shows(part), is_on) = (ctx.props::<Shows>().clone(), self.is_on.get());
    let turns = {
      let (is_on, times, all) = (self.is_on.clone(), self.times.clone(), self.are_all_there.clone());
      let (sheet, stood) = (self.sheet.clone(), self.stood.clone());
      move || {
        let at = sheet.bounds();
        *stood.lock().unwrap_or_else(PoisonError::into_inner) = (at.x, at.y);
        is_on.update(|is_on| *is_on = !*is_on);
        times.update(|times| *times += 1);
        all.set(true);
      }
    };
    let distance = if is_on { 48.0 } else { 0.0 };
    let shown: Element = match part {
      Part::Unfolds => unfolds("it", is_on.then(|| sheet("It was folded", HIGH))).into(),
      Part::Below => unfolds("it", is_on.then(|| sheet("It was folded", HIGH)))
        .below(vec![line("A line that stays"), line("Another one")])
        .into(),
      Part::Step => {
        let line = step("motion-step", State::Done { after: None }, "Read")
          .opens(Opens::Below { is_open: is_on }, Arc::new(turns.clone()));
        match is_on {
          true => line.below(sheet("What it has read", HIGH)).into(),
          false => line.into(),
        }
      }
      Part::Rows => come_and_go("it")
        .gap(Space::Sm)
        .row("first", sheet("It was there before", 0.0))
        .row_if("second", is_on.then(|| sheet("It comes and goes", 0.0)))
        .row("third", sheet("It was there before", 0.0))
        .into(),
      Part::Grows => {
        let says = if is_on {
          "One line, \nand another, \nand a third"
        } else {
          "One line"
        };
        grows("it", sheet(says, 0.0)).into()
      }
      Part::Comes if is_on => grows("it", sheet("It has come", HIGH))
        .within(TAKES_A_PLACE)
        .comes(Some(1))
        .fades(true)
        .into(),
      Part::InPlace if is_on => fades_in_place("it", sheet("It was here", 0.0)),
      Part::Comes | Part::InPlace => Column::new().into(),
      Part::Above => Column::new()
        .width(ALL)
        .child(room_above("it", distance))
        .child(sheet("It goes down", 0.0))
        .into(),
      Part::Beside => Row::new()
        .width(ALL)
        .child(room_beside("it", distance))
        .child(sheet("It goes to the right", 0.0))
        .into(),
      Part::Away if is_on => {
        let is_on = self.is_on.clone();
        folds_away(
          "it",
          motion::Shown::whole(HIGH),
          sheet("It goes", HIGH),
          Arc::new(move || is_on.set(false)),
        )
        .into()
      }
      Part::Away => Column::new().into(),
      Part::Places => {
        let mut lines = [("First", LINE), ("Second", -LINE)];
        if is_on {
          lines = [("Second", LINE), ("First", -LINE)];
        }
        let times = self.times.get();
        let lines = lines.map(|(says, by)| takes_a_place(says, Shift { times, by }, 0, &ElementRef::new(), line(says)));
        Column::new().width(ALL).with_children(lines).into()
      }
      Part::Reaches => {
        let lines = if is_on || self.are_all_there.get() { 6 } else { 2 };
        let list = Column::new()
          .width(ALL)
          .with_children((0..lines).map(|_| line("A line")));
        let high = if is_on { 6.0 } else { 2.0 } * LINE;
        reaches("it", self.times.get(), high, list, self.on_there.clone())
      }
      Part::Glides => {
        let moved = Column::new()
          .width(ALL)
          .ref_element(self.sheet.clone())
          .child(sheet("It glides", 0.0));
        let page = Column::new().key(format!("page-{is_on}")).width(ALL);
        match is_on {
          true => {
            let stood = *self.stood.lock().unwrap_or_else(PoisonError::into_inner);
            page
              .padding_top(HIGH)
              .child(glides("it", stood, &self.sheet, moved))
              .into()
          }
          false => page.padding_bottom(HIGH).child(moved).into(),
        }
      }
      Part::Behind => {
        let page = Column::new().key(format!("page-{is_on}")).width(ALL).min_height(HIGH);
        match is_on {
          true => comes_behind(ctx, page).child(sheet("It comes", HIGH)).into(),
          false => page.into(),
        }
      }
      Part::Fades => {
        let page = Column::new().width(ALL).height(HIGH);
        match is_on {
          true => {
            let at = ElementRect {
              x: 0.0,
              y: 0.0,
              width: COLUMN,
              height: HIGH,
              ..ElementRect::default()
            };
            page.child(fades_away("it", at, sheet("It goes", HIGH))).into()
          }
          false => page.child(sheet("It goes", HIGH)).into(),
        }
      }
    };
    let column = Column::new().width(ALL).overflow_visible();
    if part == Part::Step {
      return column.child(shown).child(sheet("What stands below", 0.0));
    }
    column
      .child(
        Row::new()
          .padding_bottom(Space::Sm)
          .child(quiet("Move").id(format!("motion-{part:?}")).on_click(move |_| turns())),
      )
      .child(shown)
      .child(sheet("What stands below", 0.0))
  }
}

const BESIDE: f32 = 160.0;

struct Over {
  is_on: Signal<bool>,
}

impl Component for Over {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_on: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let is_on = self.is_on.get();
    let over = is_on.then(|| {
      let held = Column::new()
        .key("over")
        .width(BESIDE)
        .child(sheet("It lies over", HIGH));
      DrawnUntil::Faded.holds(ctx, held)
    });
    let room = slides_over(Column::new().width(ALL), -24.0, is_on, true).with_children(over);
    let button = quiet("Move").id("motion-slides-over");
    let button = button.on_click({
      let is_on = self.is_on.clone();
      move |_| is_on.update(|is_on| *is_on = !*is_on)
    });
    let stack = Stack::new()
      .width(ALL)
      .stack_align(StackAlignment::TopStart)
      .child(sheet("", HIGH))
      .child(room);
    Column::new()
      .width(ALL)
      .child(Row::new().padding_bottom(Space::Sm).child(button))
      .child(stack)
  }
}
