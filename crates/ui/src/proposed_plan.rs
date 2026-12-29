use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::app::window::WindowHandle;
use lurq::components::{Column, Row, ScrollVertical, Text};
use lurq::core::{Memo, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use simpleharness_link::question::PlanReply;
use simpleharness_link::visible::written_out;

use crate::approval::more_wait;
use crate::clock::Clock;
use crate::controls::scrolled::WheelWithin;
use crate::controls::{dimmed_if, focus, growing, icon_button, split_button};
use crate::i18n::Words;
use crate::keys::{CTRL_ENTER, Keys, Listening, on_page};
use crate::menu::{self, Handle, Menu, item, note};
use crate::question::{Height, HeightProps};
use crate::reply::{Pressed, Reply};
use crate::sight::Sight;
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, height, icon};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);
const MARK: f32 = 16.0;
const BESIDE_THE_PLAN: f32 = 32.0;
const MENU: f32 = 300.0;
const OWN_WORDS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
  Answer(PlanReply),
  Close,
}

#[derive(Clone)]
pub struct ProposedPlan {
  pub id: Arc<str>,
  pub agent: String,
  pub title: String,
  pub plan: Arc<str>,
  pub waiting_behind: usize,
  pub can_allow_edits: bool,
  pub different: Signal<String>,
  pub can_be_answered: bool,
  pub answering: Option<Press>,
  pub refused: Option<String>,
  /// These three are made once, in `create`: new ones in each `render` would render the card each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
  pub on_link: Arc<dyn Fn(Pressed) + Send + Sync>,
  /// The card is gone, and the focus was in it.
  pub on_lost_focus: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for ProposedPlan {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.refused, self.waiting_behind) == (&other.id, &other.refused, other.waiting_behind)
      && self.asks_the_same(other)
      && (self.can_be_answered, &self.answering) == (other.can_be_answered, &other.answering)
      && self.different.id() == other.different.id()
      && Arc::ptr_eq(&self.on_press, &other.on_press)
      && Arc::ptr_eq(&self.on_link, &other.on_link)
      && Arc::ptr_eq(&self.on_lost_focus, &other.on_lost_focus)
  }
}

impl From<ProposedPlan> for Element {
  fn from(plan: ProposedPlan) -> Self {
    Element::component_keyed::<Card>(plan.id.clone(), plan)
  }
}

impl ProposedPlan {
  fn asks_the_same(&self, other: &Self) -> bool {
    (&self.agent, &self.title, &self.plan) == (&other.agent, &other.title, &other.plan)
      && self.can_allow_edits == other.can_allow_edits
  }

  fn can_be_pressed(&self) -> bool {
    self.can_be_answered && self.answering.is_none()
  }

  fn answer(&self) -> PlanReply {
    let different = self.different.with_untracked(|words| words.trim().to_owned());
    match different.is_empty() {
      true => PlanReply::Start {
        allow_edits: self.can_allow_edits,
      },
      false => PlanReply::SendBack { different },
    }
  }

  fn part(&self, name: &str) -> String {
    format!("{}-{name}", self.id)
  }
}

#[derive(Clone)]
struct Guard {
  seen: Arc<Mutex<Seen>>,
  has_focus: Arc<AtomicBool>,
}

struct Seen {
  plan: ProposedPlan,
  sight: Sight,
}

impl Guard {
  fn new(clock: Clock, plan: ProposedPlan) -> Self {
    let sight = Sight::new(clock);
    Self {
      seen: Arc::new(Mutex::new(Seen { plan, sight })),
      has_focus: Arc::default(),
    }
  }

  fn seen(&self) -> MutexGuard<'_, Seen> {
    self.seen.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn is_now(&self, plan: &ProposedPlan) {
    let mut seen = self.seen();
    let can_now = plan.can_be_answered && !seen.plan.can_be_answered;
    if can_now || !seen.plan.asks_the_same(plan) {
      seen.sight.is_another();
    }
    seen.plan = plan.clone();
  }

  fn can_be_pressed(&self) -> bool {
    self.seen().plan.can_be_pressed()
  }

  fn goes_down(&self) {
    self.seen().sight.goes_down();
  }

  fn click(&self, event: &MouseEvent, does: impl FnOnce(&ProposedPlan) -> Press) {
    let is_meant = self.seen().sight.is_meant(event);
    if is_meant {
      self.tell(does);
    }
  }

  fn tell(&self, does: impl FnOnce(&ProposedPlan) -> Press) {
    let seen = self.seen();
    if !(seen.plan.can_be_pressed() && seen.sight.is_seen()) {
      return;
    }
    let (press, on_press) = (does(&seen.plan), seen.plan.on_press.clone());
    drop(seen);
    on_press(press);
  }
}

fn answers(plan: &ProposedPlan) -> Press {
  Press::Answer(plan.answer())
}

fn closes(_: &ProposedPlan) -> Press {
  Press::Close
}

struct Card {
  guard: Guard,
  keys: Keys,
  _key: Listening,
  menu: Handle,
  high: Signal<f32>,
  scrolls: Signal<bool>,
  watching: Watching,
}

impl Component for Card {
  type Props = ProposedPlan;

  fn create(ctx: &mut Ctx) -> Self {
    let window = ctx
      .use_context::<WindowHandle>()
      .expect("the outermost component provides what is around the page");
    let guard = Guard::new(Clock::of(ctx), ctx.props::<ProposedPlan>().clone());
    let key = {
      let guard = guard.clone();
      // It is taken in any case, or lurq would press with it whatever has the focus, which can be the cross.
      on_page(ctx, "Ctrl+Enter", move || {
        guard.tell(answers);
        true
      })
    };
    Self {
      guard,
      keys: Keys::of(ctx),
      _key: key,
      menu: Handle::new(ctx),
      high: ctx.signal(window.info().logical_height()),
      scrolls: ctx.signal(false),
      watching: Watching::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let plan = ctx.props::<ProposedPlan>().clone();
    self.guard.is_now(&plan);
    if !plan.can_be_pressed() {
      self.menu.close();
    }
    let on_key = {
      let (keys, guard) = (self.keys.clone(), self.guard.clone());
      move |event: KeyboardEvent| {
        if event.key == "Escape" && event.focus_within && !event.composing && !keys.is_held() {
          event.stop_propagation();
          event.prevent_default();
          guard.tell(closes);
        }
      }
    };
    let refused = plan.refused.as_deref().map(|why| {
      Row::new()
        .padding_horizontal(Space::Sm)
        .padding_top(Space::Sm)
        .describe("a11y_role", "alert")
        .child(Text::new(why).variant(Type::Label.wrapped()).color(Shade::Attention))
    });
    let [comes, goes] = [(); 2].map(|()| self.guard.has_focus.clone());
    Column::new()
      .id(&*plan.id)
      .on_focus(move || comes.store(true, Ordering::Relaxed))
      .on_blur(move || goes.store(false, Ordering::Relaxed))
      .width(ALL)
      .max_height(self.high.get() / 2.0)
      .padding(Space::Sm)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .describe("a11y_role", "group")
      .describe("a11y_name", &*written_out(&plan.title))
      .on_key_down(on_key)
      .child(self.heading(ctx, &plan))
      .child(self.body(ctx, &plan))
      .with_children(refused)
      .child(self.below(ctx, &plan))
      .child(ctx.mount::<Height>(HeightProps(self.high.clone())))
  }

  fn on_unmounted(&self) {
    if self.guard.has_focus.load(Ordering::Relaxed) {
      let on_lost_focus = self.guard.seen().plan.on_lost_focus.clone();
      on_lost_focus();
    }
  }
}

impl Card {
  fn heading(&self, ctx: &mut Ctx, plan: &ProposedPlan) -> Row {
    let words = Words::of(ctx);
    let in_line = || Row::new().height(height::ROW).align_items(Alignment::Center);
    let mark = in_line().width(MARK).justify(Justify::Center).child(
      icon(words::agent_symbol(&plan.agent))
        .size(IconSize::Sm)
        .color(Shade::Text),
    );
    let kind = Text::new(&words.t("proposed_plan.plan"))
      .variant(Type::Body)
      .color(Shade::Soft)
      .nowrap();
    let title = Text::new(&written_out(&plan.title))
      .variant(Type::Strong.wrapped())
      .selectable(true);
    let title = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .padding_vertical((height::ROW - Type::Strong.wrapped_line()) / 2.0)
      .child(title);
    let close = {
      let (down, click) = (self.guard.clone(), self.guard.clone());
      let close = icon_button("x", &words.t("proposed_plan.close"))
        .id(plan.part("close"))
        .loading(plan.answering == Some(Press::Close))
        .on_click(move |event: MouseEvent| click.click(&event, closes))
        .mount(ctx);
      Row::new()
        .on_mouse_down(move |_: MouseEvent| down.goes_down())
        .child(close)
    };
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Start)
      .padding_left(Space::Sm)
      .child(mark)
      .child(in_line().child(kind))
      .child(title)
      .with_children((plan.waiting_behind > 0).then(|| in_line().child(more_wait(&words, plan.waiting_behind))))
      .child(dimmed_if(!plan.can_be_pressed(), close))
  }

  fn body(&self, ctx: &mut Ctx, plan: &ProposedPlan) -> Element {
    let (room, content) = (ctx.element_ref(), ctx.element_ref());
    self.watching.watches_only([&room, &content], {
      let (guard, scrolls) = (self.guard.clone(), self.scrolls.clone());
      let (room, content) = (room.clone(), content.clone());
      move || {
        guard.seen().sight.is_laid_out();
        set(&scrolls, content.height() > room.height() + 0.5);
      }
    });
    let text = Reply {
      id: plan.part("text").into(),
      text: plan.plan.clone(),
      grows: false,
      on_press: plan.on_link.clone(),
    };
    let content = Column::new()
      .ref_element(content)
      .width(ALL)
      .padding_horizontal(BESIDE_THE_PLAN)
      .padding_vertical(Space::Xs)
      .child(text);
    let mut body = ScrollVertical::new(content)
      .middle_button_autoscroll(true)
      .on_scroll(WheelWithin::takes(ctx))
      .ref_element(room)
      .width(ALL)
      .min_height(height::ROW)
      .flex_shrink(1.0);
    if self.scrolls.get() {
      body = body
        .border_bottom(Border::inside(1.0, Shade::Line))
        .tab_index(0)
        .focus_visible(|style| style.outline(focus()))
        .describe("a11y_role", "region")
        .describe("a11y_name", Words::of(ctx).t("proposed_plan.whole"));
    }
    Element::from(body).id(plan.part("body"))
  }

  fn below(&self, ctx: &mut Ctx, plan: &ProposedPlan) -> Row {
    let hint = Words::of(ctx).t("proposed_plan.or_say");
    let field = growing(&hint, &plan.different, OWN_WORDS)
      .placeholder(&hint)
      .read_only(plan.answering.is_some())
      .id(plan.part("different"));
    let key = plan.different.id().to_string();
    let buttons = ButtonsProps {
      plan: plan.clone(),
      guard: self.guard.clone(),
      menu: self.menu.clone(),
    };
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .padding_top(Space::Sm)
      .align_items(Alignment::End)
      .child(Column::new().flex(1.0).min_width(0.0).child(field))
      .child(ctx.mount_keyed::<Buttons>(&key, buttons))
  }
}

#[derive(Clone)]
struct ButtonsProps {
  plan: ProposedPlan,
  guard: Guard,
  menu: Handle,
}

impl PartialEq for ButtonsProps {
  fn eq(&self, other: &Self) -> bool {
    self.plan == other.plan && Arc::ptr_eq(&self.guard.seen, &other.guard.seen) && self.menu == other.menu
  }
}

struct Buttons {
  has_words: Memo<bool>,
}

impl Component for Buttons {
  type Props = ButtonsProps;

  fn create(ctx: &mut Ctx) -> Self {
    let different = ctx.props::<ButtonsProps>().plan.different.clone();
    Self {
      has_words: ctx.memo(move || different.with(|words| !words.trim().is_empty())),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ButtonsProps { plan, guard, menu } = ctx.props::<ButtonsProps>().clone();
    let words = Words::of(ctx);
    let (says, has_arrow) = match (self.has_words.get(), plan.can_allow_edits) {
      (true, _) => ("proposed_plan.send_back", false),
      (false, true) => ("proposed_plan.start_and_allow", true),
      (false, false) => ("proposed_plan.start", false),
    };
    let (down, click) = (guard.clone(), guard.clone());
    let mut button = split_button(&words.t(says), |button| {
      button
        .id(plan.part("answer"))
        .loading(matches!(plan.answering, Some(Press::Answer(_))))
        .on_click(move |event: MouseEvent| click.click(&event, answers))
    })
    .on_mouse_down(move |_| down.goes_down())
    .dimmed(!plan.can_be_pressed());
    if has_arrow {
      let can_open = {
        let guard = guard.clone();
        move || guard.can_be_pressed()
      };
      button = button.arrow(&menu, &words.t("proposed_plan.other_ways"), can_open, |arrow| {
        arrow.id(plan.part("ways"))
      });
    } else {
      menu.close();
    }
    let ways = has_arrow.then(|| ways_to_start(&words, &plan, &guard, &menu));
    Row::new()
      .height(height::FIELD)
      .align_items(Alignment::Center)
      .child(button.mount(ctx))
      .with_children(ways)
  }
}

fn ways_to_start(words: &Words, plan: &ProposedPlan, guard: &Guard, handle: &Handle) -> Menu {
  let starts = |allow_edits: bool| {
    let guard = guard.clone();
    move || {
      // The menu is closed by now, and the card can be gone before the focus is back on its button.
      guard.has_focus.store(true, Ordering::Relaxed);
      guard.tell(|_| Press::Answer(PlanReply::Start { allow_edits }));
    }
  };
  let (allows, asks) = (starts(true), starts(false));
  let allow = item(&words.t("proposed_plan.start_and_allow"))
    .shortcut(&words.t(CTRL_ENTER))
    .id(plan.part("allow"))
    .on_select(starts(true));
  let ask = item(&words.t("proposed_plan.start_and_ask"))
    .id(plan.part("ask"))
    .on_select(starts(false))
    // The key beside the first one does the same here as well.
    .on_open_aside(move |event: MouseEvent| match event.from_keyboard {
      true => allows(),
      false => asks(),
    });
  menu::menu(handle)
    .id(plan.part("menu"))
    .width(MENU)
    .grows()
    .placement(Placement::TopEnd)
    .item(allow)
    .item(ask)
    .child(note(&words.t("proposed_plan.allowing_sets")))
}

pub fn opened(
  words: &Words,
  id: &str,
  plan: Arc<str>,
  different: Option<&str>,
  on_link: Arc<dyn Fn(Pressed) + Send + Sync>,
) -> Element {
  let plan = Reply {
    id: id.into(),
    text: plan,
    grows: false,
    on_press: on_link,
  };
  let different = different.map(|different| {
    let says = |text: &str, shade: Shade| {
      Text::new(&written_out(text))
        .variant(Type::Label.wrapped())
        .color(shade)
        .selectable(true)
    };
    Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .child(says(&words.t("proposed_plan.different"), Shade::Soft))
      .child(says(different, Shade::Text))
  });
  Column::new()
    .width(ALL)
    .spacing(Space::Md)
    .padding_horizontal(Space::Md)
    .padding_vertical(Space::Sm)
    .rounded(Radius::Lg)
    .background(Shade::Frame)
    .border_inside(1.0, Shade::Line)
    .child(plan.small())
    .with_children(different)
    .into()
}
