mod permissions;
pub use permissions::Permissions;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Placement};
use lurq::app::events::MouseEvent;
use lurq::app::theme::{IconSize, Theme};
use lurq::app::window::WindowHandle;
use lurq::components::{self, Column, Row, ScrollVertical, Text};
use lurq::core::{ElementRect, ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ScrollState};
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonSize};
use simpleharness_link::approval::Typed;
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::clock::Clock;
use crate::controls::scrolled::WheelWithin;
use crate::controls::{dimmed_if, focus, plain, split_button, tip};
use crate::explained::{Explained, Holder, KeptClear};
use crate::i18n::Words;
use crate::keys::{CTRL_ENTER, Keys, Listening, on_page};
use crate::menu::{self, Handle, Line, Menu, item, note};
use crate::question::{Height, HeightProps};
use crate::rows::{self, changed};
use crate::sight::Sight;
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, height, icon};
use crate::words;
use crate::worktree::LostFiles;

const ALL: Dimension = Dimension::Pct(100.0);
const MARK: f32 = 14.0;
const MENU: f32 = 260.0;
const OVER_THE_BUTTONS: f32 = 19.0;

const LEAST_BESIDE_THE_NAME: f32 = 240.0;
const LEAST_BESIDE_THE_VERB: f32 = 160.0;

/// Fewer can be an indentation.
const MANY_SPACES: usize = 17;
const MANY_LINES: usize = 3;

/// In letters. A longer one stands out from the others, and all texts would begin far away from their names.
const LONGEST_NAME: usize = 12;
const AROUND_NAME: usize = 2;
const BELOW_NAME: usize = 4;
const WIDEST_NAME: Dimension = Dimension::Pct(50.0);

const LEFT_TO_RIGHT: char = '\u{200e}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Allow,
  Deny,
  Offer(usize),
  Link { want: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
  Now,
  NotYet,
  OnceSeenAgain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
  /// A line end at its end is not shown. In what is typed it is the Enter by which that is carried out: use `Typed`.
  Code(String),
  Typed(String),
  /// As `Typed`, where each key that writes no letter stands at its place.
  Pressed(Vec<Typed>),
  ToolWith {
    tool: String,
    sent: Vec<Listed>,
  },
  Link(String),
  Words(String),
  Worktree {
    branch: String,
    unseen: Option<String>,
    lost: Vec<LostFiles>,
    stays: Option<String>,
  },
  Program {
    name: String,
    by: Option<String>,
    file: Option<String>,
    warning: Option<String>,
    note: Option<String>,
    script: Option<String>,
  },
  /// Alone in its approval, what needs more than a line goes below the verb and the buttons, where it has the whole width.
  Message {
    words: String,
    end: Option<String>,
  },
  MessageTo {
    to: String,
    leads: bool,
    words: String,
    warns: Option<String>,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
  /// Empty for what has none.
  pub name: String,
  pub text: String,
  /// It stands beside the name, and the text then below both.
  pub mark: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
  pub verb: String,
  pub about: About,
  pub explained: Option<Explained>,
  pub beside: Vec<String>,
  /// On a line of its own, below what it is about.
  pub below: Option<String>,
  pub lines: Option<Lines>,
  pub left_out_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
  pub says: String,
  pub detail: Option<String>,
  pub note: Option<String>,
}

pub type OnPress = Arc<dyn Fn(u64, Press, Option<&ElementRef>) + Send + Sync>;

#[derive(Clone)]
pub struct Approval {
  /// The next one in the same place keeps it, so that the focus stays on its button.
  pub id: Arc<str>,
  pub number: u64,
  pub agent: String,
  /// `None` if the agent of the chat asks itself.
  pub asked_by: Option<String>,
  pub waiting_behind: usize,
  pub wants: Arc<[Want]>,
  pub permissions: Option<Permissions>,
  pub instead_of_once: Option<String>,
  pub offers: Arc<[Offer]>,
  pub can_be_allowed: When,
  pub can_be_answered: bool,
  pub answering: Option<Press>,
  pub refused: Option<String>,
  /// Made once, in `create`: a new one in each `render` would render the row each time.
  pub on_press: OnPress,
  /// The row has gone and the focus was in it, so that nothing has it now. Made once as well.
  pub on_lost_focus: Arc<dyn Fn(u64) + Send + Sync>,
}

impl PartialEq for Approval {
  fn eq(&self, other: &Self) -> bool {
    self.asks_the_same(other)
      && (&self.id, self.can_be_allowed, self.can_be_answered)
        == (&other.id, other.can_be_allowed, other.can_be_answered)
      && (self.answering, &self.refused, self.waiting_behind) == (other.answering, &other.refused, other.waiting_behind)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
      && Arc::ptr_eq(&self.on_lost_focus, &other.on_lost_focus)
  }
}

impl From<Approval> for Element {
  fn from(approval: Approval) -> Self {
    Element::component_keyed::<Asking>(approval.id.clone(), approval)
  }
}

impl Approval {
  fn asks_the_same(&self, other: &Self) -> bool {
    (self.number, &self.agent, &self.asked_by) == (other.number, &other.agent, &other.asked_by)
      && self.permissions == other.permissions
      && (&self.wants, &self.instead_of_once, &self.offers) == (&other.wants, &other.instead_of_once, &other.offers)
  }

  fn takes(&self, press: Press) -> bool {
    match press {
      Press::Link { .. } => true,
      Press::Deny => self.answering.is_none() && self.can_be_answered,
      Press::Allow | Press::Offer(_) => self.takes(Press::Deny) && self.can_be_allowed == When::Now,
    }
  }

  fn waits_for_nothing(&self) -> bool {
    self.can_be_answered && self.can_be_allowed == When::Now
  }

  fn shows_first(&self) -> Option<usize> {
    let mut wants = self.wants.iter();
    let link = wants.position(|want| matches!(want.about, About::Link(_)));
    link.filter(|_| self.can_be_allowed == When::OnceSeenAgain)
  }

  fn part(&self, name: &str) -> String {
    format!("{}-{name}", self.id)
  }
}

#[derive(Clone)]
struct Guard(Arc<Mutex<Seen>>);

struct Seen {
  approval: Approval,
  sight: Sight,
  end: ElementRef,
  generation: u64,
}

impl Guard {
  fn new(clock: Clock, approval: Approval) -> Self {
    let seen = Seen {
      approval,
      sight: Sight::new(clock),
      end: ElementRef::new(),
      generation: 0,
    };
    Self(Arc::new(Mutex::new(seen)))
  }

  fn seen(&self) -> MutexGuard<'_, Seen> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn has_changed_to(&self, approval: &Approval) -> (bool, u64) {
    let mut seen = self.seen();
    let can_now = approval.waits_for_nothing() && !seen.approval.waits_for_nothing();
    let is_another = !seen.approval.asks_the_same(approval);
    let is_new = can_now || is_another;
    seen.approval = approval.clone();
    if is_another {
      seen.generation += 1;
    }
    if is_new {
      seen.sight.is_another();
      seen.end = ElementRef::new();
    }
    (is_new, seen.generation)
  }

  fn goes_down(&self) {
    self.seen().sight.goes_down();
  }

  fn click(&self, press: Press, event: &MouseEvent) {
    let mut seen = self.seen();
    if seen.sight.is_meant(event) {
      self.tell(seen, press, None);
    }
  }

  fn press(&self, press: Press) {
    self.tell(self.seen(), press, None);
  }

  fn press_link(&self, want: usize, link: &ElementRef) {
    self.tell(self.seen(), Press::Link { want }, Some(link));
  }

  fn ctrl_enter(&self) {
    let seen = self.seen();
    let shows = seen
      .approval
      .shows_first()
      .filter(|_| seen.approval.answering.is_none());
    self.tell(seen, shows.map_or(Press::Allow, |want| Press::Link { want }), None);
  }

  fn takes(&self, press: Press) -> bool {
    self.seen().approval.takes(press)
  }

  fn tell(&self, seen: MutexGuard<'_, Seen>, press: Press, link: Option<&ElementRef>) {
    let approval = &seen.approval;
    let can_come_at_once = matches!(press, Press::Link { .. });
    if !(approval.takes(press) && (can_come_at_once || seen.sight.is_seen())) {
      return;
    }
    let (number, on_press) = (approval.number, approval.on_press.clone());
    drop(seen);
    on_press(number, press, link);
  }
}

#[derive(Clone, Default)]
struct Unfolded {
  generation: u64,
  wants: BTreeSet<usize>,
}

struct Asking {
  guard: Guard,
  _key: Listening,
  focus: FocusHandle,
  frame: ElementRef,
  menu: Handle,
  has_focus: Arc<AtomicBool>,
  comes_back: Arc<AtomicBool>,
  high: Signal<f32>,
  scrolls: Signal<bool>,
  unseen: Signal<Unseen>,
  unfolded: Signal<Unfolded>,
  beside_the_buttons: Signal<f32>,
  row_width: Signal<f32>,
  watching: Watching,
  watching_the_buttons: Watching,
  scrolled: ScrollState,
}

impl Component for Asking {
  type Props = Approval;

  fn create(ctx: &mut Ctx) -> Self {
    let window = ctx
      .use_context::<WindowHandle>()
      .expect("the outermost component provides what is around the page");
    let guard = Guard::new(Clock::of(ctx), ctx.props::<Approval>().clone());
    let key = {
      let guard = guard.clone();
      // It is taken in any case, or lurq would press the button that has the focus with it, which can be "Deny".
      on_page(ctx, "Ctrl+Enter", move || {
        guard.ctrl_enter();
        true
      })
    };
    let high = ctx.signal(window.info().logical_height());
    let frame = KeptClear::provide(ctx, window);
    let (menu, comes_back) = (Handle::new(ctx), Arc::new(AtomicBool::new(false)));
    ctx.on_effect({
      let (arrow, comes_back) = (menu.button.focus_signal(), comes_back.clone());
      move || {
        if arrow.get() {
          comes_back.store(false, Ordering::Relaxed);
        }
      }
    });
    Self {
      guard,
      _key: key,
      focus: ctx.focus_handle(),
      frame,
      menu,
      has_focus: Arc::default(),
      comes_back,
      high,
      scrolls: ctx.signal(false),
      unseen: Signal::new(Unseen::default()),
      unfolded: ctx.signal(Unfolded::default()),
      beside_the_buttons: Signal::new(0.0),
      row_width: Signal::new(0.0),
      watching: Watching::default(),
      watching_the_buttons: Watching::default(),
      scrolled: ScrollState::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let approval = ctx.props::<Approval>().clone();
    let (is_new, generation) = self.guard.has_changed_to(&approval);
    if is_new {
      self.scrolled.set_scroll_pending(0.0, 0.0);
    }
    if is_new || !approval.takes(Press::Allow) {
      self.menu.close();
    }
    let who = approval.asked_by.as_ref().unwrap_or(&approval.agent);
    let asks = Words::of(ctx).t_args("approval.asks", [("who", written_out(who))]);
    let symbol = icon(words::agent_symbol(&approval.agent))
      .size(IconSize::Sm)
      .color(Shade::Text);
    let mark = Row::new()
      .size(MARK, height::ROW)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(symbol);
    let below = self.verb_if_below(ctx, &approval);
    let (whole, buttons) = (ctx.element_ref(), ctx.element_ref());
    let side = self.side(ctx, &approval, below.is_some()).ref_element(buttons.clone());
    self.watching_the_buttons.watches_only([&whole, &buttons], {
      let (beside, whole, buttons) = (self.beside_the_buttons.clone(), whole.clone(), buttons.clone());
      let width = self.row_width.clone();
      move || {
        set(&beside, whole.width() - buttons.width());
        set(&width, whole.width());
      }
    });

    let line = Row::new()
      .ref_element(whole)
      .width(ALL)
      .align_items(Alignment::Start)
      .child(mark);
    let asked: Element = if let Some(permissions) = &approval.permissions {
      self.permissions(ctx, &approval, permissions, line, side)
    } else {
      let body = self.body(ctx, &approval, below.is_some(), generation);
      match below {
        None => line.flex_shrink(1.0).child(body).child(side).into(),
        Some(verb) => {
          let body = Row::new()
            .width(ALL)
            .flex_shrink(1.0)
            .min_height(0.0)
            .padding_left(MARK)
            .child(body);
          Column::new()
            .width(ALL)
            .flex_shrink(1.0)
            .min_height(0.0)
            .child(line.flex_shrink(0.0).child(verb).child(side))
            .child(body)
            .into()
        }
      }
    };
    let refused = approval.refused.as_deref().map(|why| {
      Column::new()
        .padding_left(MARK + Space::Sm.px())
        .padding_vertical(Space::Xs)
        .describe("a11y_role", "alert")
        .child(
          Text::new(&from_the_left(why))
            .variant(Type::Label.wrapped())
            .color(Shade::Attention),
        )
    });
    let [comes, goes] = [(); 2].map(|()| self.has_focus.clone());
    Column::new()
      .id(&*approval.id)
      .ref_element(self.frame.clone())
      .on_focus(move || comes.store(true, Ordering::Relaxed))
      .on_blur(move || goes.store(false, Ordering::Relaxed))
      .width(ALL)
      .max_height(self.high.get() / 2.0)
      .padding(Space::Sm)
      .padding_left(Space::Md)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .describe("a11y_role", "group")
      .describe("a11y_name", asks)
      .child(asked)
      .with_children(refused)
      .child(ctx.mount::<Height>(HeightProps(self.high.clone())))
  }

  fn on_unmounted(&self) {
    if self.comes_back.load(Ordering::Relaxed) || self.has_focus.load(Ordering::Relaxed) {
      let (number, on_lost_focus) = {
        let seen = self.guard.seen();
        (seen.approval.number, seen.approval.on_lost_focus.clone())
      };
      on_lost_focus(number);
    }
  }
}

pub(crate) fn holder(id: &str, name: &str) -> Row {
  Row::new()
    .flex_full(1.0, 0.0, Some(LEAST_BESIDE_THE_VERB))
    .align_items(Alignment::Start)
    .id(id)
    .rounded(Radius::Sm)
    .focus_visible(|style| style.outline(focus()))
    .tab_index(0)
    .describe("a11y_role", "group")
    .describe("a11y_name", name)
}

impl Asking {
  fn verb_if_below(&self, ctx: &mut Ctx, approval: &Approval) -> Option<Row> {
    let [want] = &*approval.wants else {
      return None;
    };
    let About::Message { words: message, end } = &want.about else {
      return None;
    };
    let (words, look) = (Words::of(ctx), ctx.theme().clone());
    let wide = |text: &str| {
      let text = written_out(text);
      ctx
        .app_ref()
        .measure_text(&text, &look.typography_style(Type::Label))
        .width
        + Space::Sm.px()
    };
    let asked_by = approval.asked_by.as_deref();
    let before = asked_by.map_or(0.0, wide) + wide(&want.verb);
    let needs = before + wide(message).max(end.as_deref().map_or(0.0, wide));
    let is_a_line = message.lines().count() == 1;
    if is_a_line && MARK + 2.0 * Space::Sm.px() + needs <= self.beside_the_buttons.get() {
      return None;
    }
    let says = |text: &str, shade: Shade| says(&look, &words, text, shade).padding_right(Space::Sm).max_width(ALL);
    let before = Row::new()
      .flex(1.0)
      .min_width(0.0)
      .wrap()
      .padding_horizontal(Space::Sm)
      .with_children(asked_by.map(|asked_by| says(asked_by, Shade::Text)))
      .child(says(&want.verb, Shade::Soft));
    Some(before)
  }

  fn body(&self, ctx: &mut Ctx, approval: &Approval, is_below: bool, generation: u64) -> Element {
    let (room, content, end) = (ctx.element_ref(), ctx.element_ref(), self.guard.seen().end.clone());
    let words = Words::of(ctx);
    let look = ctx.theme().clone();
    let mut texts = Texts {
      ctx,
      look: look.clone(),
      all: Vec::new(),
    };
    let asked_by = approval
      .asked_by
      .as_deref()
      .filter(|_| !is_below)
      .map(|asked_by| texts.in_front(Type::Label, says(&look, &words, asked_by, Shade::Text)));
    let wants = approval.wants.iter().enumerate();
    let wants = Column::new()
      .flex_full(1.0, 0.0, Some(LEAST_BESIDE_THE_NAME))
      .with_children(wants.map(|(at, want)| match (&want.about, is_below) {
        (About::Message { words: text, end }, true) => message(&words, &mut texts, text, end.as_deref()).into(),
        _ => Element::from(self.want(&words, &mut texts, approval, at, want, generation)),
      }))
      .child(Row::new().width(ALL).ref_element(end.clone()));
    let texts: Arc<[Placed]> = texts.all.into();
    // lurq tells one element after the other where it is, and where the texts are is known only once it tells the end.
    self.watching.watches_only([&room, &end], {
      let (guard, scrolls, unseen) = (self.guard.clone(), self.scrolls.clone(), self.unseen.clone());
      let (room, content) = (room.clone(), content.clone());
      move || {
        guard.seen().sight.is_laid_out();
        set(&scrolls, content.height() > room.height() + 0.5);
        set(&unseen, Unseen::of(&texts, room.bounds()));
      }
    });
    // The bar for scrolling stands in what is free at the right.
    let content = Row::new()
      .ref_element(content)
      .wrap()
      .width(ALL)
      .align_items(Alignment::Start)
      .padding_horizontal(Space::Sm)
      .with_children(asked_by)
      .child(wants);
    let mut body = ScrollVertical::new(content)
      .with_scroll_state(self.scrolled.clone())
      .middle_button_autoscroll(true)
      .on_scroll(WheelWithin::takes(ctx))
      .ref_element(room)
      .flex(1.0)
      .min_width(0.0)
      .max_height(ALL);
    if self.scrolls.get() {
      body = body
        .tab_index(0)
        .rounded(Radius::Sm)
        .focus_visible(|style| style.outline(focus()))
        .describe("a11y_role", "region")
        .describe("a11y_name", words.t("approval.what_is_asked"));
    }
    Element::from(body).id(approval.part("body"))
  }

  fn want(
    &self,
    words: &Words,
    texts: &mut Texts,
    approval: &Approval,
    at: usize,
    want: &Want,
    generation: u64,
  ) -> Row {
    let look = texts.look.clone();
    let verb = Text::new(&want.verb).variant(Type::Label).color(Shade::Soft).nowrap();
    let verb = texts.in_front(Type::Label, in_line(verb));
    let mut shows = None;
    let mut placed = false;
    let (about, of): (Element, Type) = match &want.about {
      About::Code(code) => match folded_command(code) {
        None => {
          let code = Pieces::from_the_left(words).of(code);
          (spelled(&look, &code, Type::Code, Shade::Text).into(), Type::Code)
        }
        Some((hidden, first, last)) => {
          placed = true;
          let open = self.unfolded.get();
          let is_open = open.generation == generation && open.wants.contains(&at);
          let id = approval.part(&format!("more-{at}"));
          let unfolded = self.unfolded.clone();
          let toggle = Keys::of(texts.ctx).presses().once(&id, move || {
            unfolded.update(|open| {
              if open.generation != generation {
                *open = Unfolded::default();
                open.generation = generation;
              }
              if !open.wants.remove(&at) {
                open.wants.insert(at);
              }
            });
          });
          let (symbol, label) = match is_open {
            true => ("chevron-up", words.t("common.show_less")),
            false => ("chevron-down", words.t_count("approval.show_more_lines", hidden)),
          };
          let more: Element = rows::row(&label).symbol(symbol).quiet().id(id).on_click(toggle).into();
          let block = match is_open {
            true => {
              let all = Pieces::from_the_left(words).of(code);
              Column::new()
                .width(ALL)
                .spacing(Space::Xs)
                .child(texts.in_front(Type::Code, spelled(&look, &all, Type::Code, Shade::Text)))
                .child(more)
            }
            false => {
              let first = Pieces::from_the_left(words).of(first);
              let last = Pieces::from_the_left(words).of(last);
              Column::new()
                .width(ALL)
                .padding_vertical(around(line(&look.typography_style(Type::Code.wrapped()))))
                .spacing(Space::Xs)
                .child(texts.unpadded(Type::Code, rich(&look, &first, Type::Code, Shade::Text)))
                .child(more)
                .child(texts.unpadded(Type::Code, rich(&look, &last, Type::Code, Shade::Text)))
            }
          };
          (block.into(), Type::Code)
        }
      },
      About::Typed(text) => {
        let text = Pieces::from_the_left(words).typed(text);
        (spelled(&look, &text, Type::Code, Shade::Text).into(), Type::Code)
      }
      About::Pressed(typed) => {
        let typed = Pieces::from_the_left(words).pressed(typed);
        (spelled(&look, &typed, Type::Code, Shade::Text).into(), Type::Code)
      }
      About::ToolWith { tool, sent } => {
        let letter = texts
          .ctx
          .app_ref()
          .measure_text("0", &look.typography_style(Type::Code));
        (list(&look, words, letter.width, tool, sent).into(), Type::Code)
      }
      About::Worktree { branch, .. } => {
        let branch = Pieces::from_the_left(words).of(branch);
        (spelled(&look, &branch, Type::Code, Shade::Text).into(), Type::Code)
      }
      About::Words(text) => {
        let text = Pieces::new(words).of(text);
        (spelled(&look, &text, Type::Label, Shade::Text).into(), Type::Label)
      }
      About::Program {
        name,
        by,
        file,
        warning,
        note,
        script,
      } => {
        placed = true;
        let block = program(
          texts,
          words,
          name,
          by.as_deref(),
          file.as_deref(),
          warning.as_deref(),
          note.as_deref(),
          script.as_deref(),
        );
        (block.into(), Type::Label)
      }
      About::Message { words: text, end } => {
        return Row::new()
          .wrap()
          .width(ALL)
          .align_items(Alignment::Start)
          .child(verb)
          .child(message(words, texts, text, end.as_deref()));
      }
      About::MessageTo { to, leads: false, .. } => {
        let name = says(&look, words, to, Shade::Text).flex_shrink(1.0);
        (name.into(), Type::Label)
      }
      About::Link(name) | About::MessageTo { to: name, .. } => {
        let (guard, own) = (self.guard.clone(), texts.ctx.element_ref());
        let pressed = own.clone();
        let link = leads(&own, name)
          .on_click(move |_| guard.press_link(at, &pressed))
          .child(says(&look, words, name, Shade::Link).flex_shrink(1.0));
        if approval.shows_first() == Some(at) {
          let (guard, moves) = (self.guard.clone(), self.focus.clone());
          let label = words.t("approval.show_the_change");
          let show = leads(&texts.ctx.element_ref(), &label)
            .on_click(move |event: MouseEvent| {
              // This one goes as soon as the change is there.
              match event.from_keyboard {
                true => moves.focus_visible(&own),
                false => moves.focus(&own),
              }
              guard.press_link(at, &own);
            })
            .child(says(&look, words, &label, Shade::Attention));
          shows = Some(Element::from(show).id(approval.part("show")));
        }
        let link = Element::from(link).id(approval.part(&format!("link-{at}")));
        (link, Type::Label)
      }
    };
    let beside = want
      .beside
      .iter()
      .map(|beside| says(&look, words, beside, Shade::Soft).into());
    let lines = want.lines.map(|lines| in_line(changed(lines)).into());
    let left_out = want.left_out_bytes.map(|bytes| {
      let left_out = words.t_args("approval.left_out", [("size", words.size(bytes))]);
      says(&look, words, &left_out, Shade::Attention).into()
    });
    let beside = beside.chain(lines).chain(shows).chain(left_out);
    let shown = match placed {
      true => Column::new().max_width(ALL).child(about),
      false => texts.in_front(of, about),
    };
    let about = Row::new()
      .flex_full(1.0, 0.0, Some(LEAST_BESIDE_THE_VERB))
      .wrap()
      .align_items(Alignment::Start)
      .child(shown)
      .with_children(beside.map(|beside: Element| texts.in_front(Type::Label, beside)));
    let below = want.below.as_deref();
    let below = below.map(|below| texts.in_front(Type::Label, says(&look, words, below, Shade::Soft)));
    let about = about.with_children(below.map(|below| Row::new().width(ALL).child(below)));
    let about = match &want.about {
      About::MessageTo { words: text, warns, .. } => {
        let text = message(words, texts, text, None);
        let warns = warns.as_deref();
        let warns = warns.map(|warns| texts.in_front(Type::Label, says(&look, words, warns, Shade::Attention)));
        about
          .child(Row::new().width(ALL).child(text))
          .with_children(warns.map(|warns| Row::new().width(ALL).child(warns)))
      }
      About::Worktree {
        unseen, lost, stays, ..
      } => {
        let mut says = |text: &Option<String>, shade| {
          let text = text.as_deref()?;
          Some(texts.in_front(Type::Label, says(&look, words, text, shade)))
        };
        let (unseen, stays) = (says(unseen, Shade::Attention), says(stays, Shade::Soft));
        let lost: Vec<_> = lost
          .iter()
          .map(|lost| texts.unpadded(Type::Label, lost.clone()).width(ALL))
          .collect();
        let below = unseen.into_iter().chain(lost).chain(stays);
        let below = below.map(|below| Row::new().width(ALL).child(below).into());
        // What was unfolded in the question before is folded in this one.
        let below = Column::new()
          .key(generation.to_string())
          .width(ALL)
          .with_children(below.collect::<Vec<Element>>());
        about.child(below)
      }
      _ => about,
    };
    let about = match &want.explained {
      Some(explained) => {
        let id = approval.part(&format!("command-{at}"));
        let name = written_out(&explained.command).into();
        explained.mount(texts.ctx, &id, Holder::Asked { name }, about)
      }
      None => about.into(),
    };
    Row::new()
      .wrap()
      .width(ALL)
      .align_items(Alignment::Start)
      .child(verb)
      .child(about)
  }

  fn side(&self, ctx: &mut Ctx, approval: &Approval, is_line: bool) -> Column {
    let denies = approval.answering == Some(Press::Deny);
    let allows = approval.answering.is_some() && !denies;
    let words = Words::of(ctx);
    let look_first = approval.can_be_allowed == When::OnceSeenAgain;
    let deny = plain(&words.t("approval.deny"))
      .size(ButtonSize::Sm)
      .id(approval.part("deny"))
      .loading(denies);
    let (down, click, opens) = (self.guard.clone(), self.guard.clone(), self.guard.clone());
    let what_else = words.t("approval.what_else");
    let is_a_program = !approval.wants.is_empty()
      && approval
        .wants
        .iter()
        .all(|want| matches!(want.about, About::Program { .. }));
    let (label, primary) = match (&approval.permissions, approval.offers.first()) {
      (Some(_), Some(offer)) => (Arc::from(offer.says.as_str()), Press::Offer(0)),
      _ if is_a_program => (words.t("approval.allow_in_chat"), Press::Allow),
      _ => (words.t("approval.allow"), Press::Allow),
    };
    let allow = split_button(&label, |button| {
      button
        .id(approval.part("allow"))
        .loading(allows)
        .on_click(move |event: MouseEvent| click.click(primary, &event))
    })
    .on_mouse_down(move |_| down.goes_down());
    let has_more = !approval.offers.is_empty();
    let allow = match has_more {
      true => allow.arrow(
        &self.menu,
        &what_else,
        move || opens.takes(Press::Allow),
        |arrow| {
          arrow
            .id(approval.part("offers"))
            .tooltip(tip(&what_else).disabled(look_first))
        },
      ),
      false => allow,
    };
    let allow = allow.dimmed(!approval.takes(Press::Allow)).mount(ctx);
    // Around what is dimmed, for that hears no pointer.
    let allow = Row::new().child(allow);
    let allow = tip(&words.t("approval.look_first"))
      .disabled(!look_first)
      .mount(ctx, allow);
    let buttons = Row::new()
      // A press on what is dimmed would take the focus from whatever has it.
      .focusable(false)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(dimmed_if(
        allows || !approval.can_be_answered,
        self.meant(deny, Press::Deny),
      ))
      .child(allow);
    let rest = ctx.mount::<Rest>(RestProps {
      id: approval.part("rest").into(),
      unseen: self.unseen.clone(),
      waiting_behind: approval.waiting_behind,
    });
    let side = Column::new().align_items(Alignment::End);
    let side = match is_line {
      true => side.child(
        Row::new()
          .spacing(Space::Sm)
          .align_items(Alignment::Center)
          .child(rest)
          .child(buttons),
      ),
      false => side.child(buttons).child(rest),
    };
    side.with_children(has_more.then(|| self.offers(&words, approval)))
  }

  fn meant(&self, button: Button, press: Press) -> Row {
    let (down, click) = (self.guard.clone(), self.guard.clone());
    Row::new()
      .on_mouse_down(move |_: MouseEvent| down.goes_down())
      .child(button.on_click(move |event: MouseEvent| click.click(press, &event)))
  }

  fn offers(&self, words: &Words, approval: &Approval) -> Menu {
    let presses = |press: Press| {
      let (guard, comes_back) = (self.guard.clone(), self.comes_back.clone());
      move || {
        // The menu is closed by now, and the row can be gone before the focus is back on its button.
        comes_back.store(true, Ordering::Relaxed);
        guard.press(press);
      }
    };
    let says = match &approval.instead_of_once {
      Some(says) => from_the_left(says),
      None => words.t("approval.allow_once").to_string(),
    };
    let once = || {
      item(&says)
        .shortcut(&words.t(CTRL_ENTER))
        .id(approval.part("once"))
        .on_select(presses(Press::Allow))
    };
    let mut menu = menu::menu(&self.menu)
      .id(approval.part("menu"))
      .width(MENU)
      .grows()
      .placement(Placement::TopEnd)
      .offset(Space::Xxs.px(), OVER_THE_BUTTONS);
    if approval.permissions.is_none() {
      menu = menu.item(once());
    }
    for (at, offer) in approval.offers.iter().enumerate() {
      let (once, this) = (presses(Press::Allow), presses(Press::Offer(at)));
      let mut entry = item(&from_the_left(&offer.says))
        .id(approval.part(&format!("offer-{at}")))
        .on_select(this.clone())
        // The key beside the first one allows that here as well.
        .on_open_aside(move |event: MouseEvent| match event.from_keyboard {
          true => once(),
          false => this(),
        });
      if let Some(detail) = &offer.detail {
        entry = entry.named(&from_the_left(detail));
      }
      menu = menu.item(entry);
      if let Some(says) = &offer.note {
        menu = menu.child(note(says));
      }
    }
    if approval.permissions.is_some() {
      menu = menu.item(once());
    }
    menu
  }
}

pub(crate) fn more_wait(words: &Words, waiting_behind: usize) -> Text {
  Text::new(&words.t_count("approval.more_wait", waiting_behind))
    .id("more-wait")
    .variant(Type::Label)
    .color(Shade::Soft)
    .nowrap()
    .flex_shrink(0.0)
}

struct Placed {
  place: ElementRef,
  line: f32,
  unpadded: bool,
}

struct Texts<'ctx> {
  ctx: &'ctx mut Ctx,
  look: Theme,
  all: Vec<Placed>,
}

impl Texts<'_> {
  /// The gap is its own, for that of a row that wraps would be between its lines as well.
  fn in_front(&mut self, of: Type, text: impl Into<Element>) -> Column {
    let place = self.ctx.element_ref();
    let style = self.look.typography_style(of.wrapped());
    self.all.push(Placed {
      place: place.clone(),
      line: line(&style),
      unpadded: false,
    });
    Column::new()
      .ref_element(place)
      .max_width(ALL)
      .padding_right(Space::Sm)
      .child(text)
  }

  fn unpadded(&mut self, of: Type, text: impl Into<Element>) -> Column {
    let place = self.ctx.element_ref();
    let style = self.look.typography_style(of.wrapped());
    self.all.push(Placed {
      place: place.clone(),
      line: line(&style),
      unpadded: true,
    });
    Column::new()
      .ref_element(place)
      .max_width(ALL)
      .padding_right(Space::Sm)
      .child(text)
  }
}

/// One text for those who count the lines that are not seen.
fn message(words: &Words, texts: &mut Texts, text: &str, end: Option<&str>) -> Column {
  let look = texts.look.clone();
  let end = end.map(|end| {
    let end = Pieces::from_the_left(words).of(end);
    let line = rich(&look, &end, Type::Label, Shade::Soft);
    Column::new().padding_bottom(Space::Xs).child(line)
  });
  let text = Pieces::new(words).of(text);
  let whole = Column::new()
    .child(spelled(&look, &text, Type::Label, Shade::Text))
    .with_children(end);
  texts.in_front(Type::Label, whole)
}

fn leads(own: &ElementRef, name: &str) -> components::Button {
  components::Button::empty()
    .ref_element(own.clone())
    .rounded(Radius::Sm)
    .focus_visible(|style| style.outline(focus()))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", "link")
    .describe("a11y_name", &*written_out(name))
}

fn in_line(what: impl Into<Element>) -> Row {
  Row::new()
    .height(height::ROW)
    .align_items(Alignment::Center)
    .child(what)
}

fn line(style: &TextStyle) -> f32 {
  style.line_height * style.font_size
}

fn around(line: f32) -> f32 {
  (height::ROW - line) / 2.0
}

fn says(look: &Theme, words: &Words, text: &str, shade: Shade) -> Column {
  spelled(look, &Pieces::from_the_left(words).of(text), Type::Label, shade)
}

#[allow(clippy::too_many_arguments)]
fn program(
  texts: &mut Texts,
  words: &Words,
  name: &str,
  by: Option<&str>,
  file: Option<&str>,
  warning: Option<&str>,
  note: Option<&str>,
  script: Option<&str>,
) -> Column {
  let look = texts.look.clone();
  let text = |says: &str, of: Type, shade: Shade| {
    let pieces = Pieces::from_the_left(words).of(says);
    rich(&look, &pieces, of, shade)
  };
  let target = Row::new()
    .width(ALL)
    .wrap()
    .align_items(Alignment::Start)
    .spacing(Space::Sm)
    .child(text(name, Type::Label, Shade::Text).flex_shrink(1.0).min_width(0.0))
    .with_children(by.map(|by| text(by, Type::Label, Shade::Soft).flex_shrink(1.0).min_width(0.0)));
  let style = look.typography_style(Type::Label.wrapped());
  Column::new()
    .width(ALL)
    .padding_vertical(around(line(&style)))
    .spacing(Space::Xxs)
    .child(texts.unpadded(Type::Label, target))
    .with_children(file.map(|file| texts.unpadded(Type::Label, text(file, Type::Label, Shade::Soft))))
    .with_children(warning.map(|warning| texts.unpadded(Type::Label, text(warning, Type::Label, Shade::Attention))))
    .with_children(note.map(|note| texts.unpadded(Type::Label, text(note, Type::Label, Shade::Soft))))
    .with_children(script.map(|script| texts.unpadded(Type::Code, text(script, Type::Code, Shade::Soft))))
}

fn list(look: &Theme, words: &Words, letter: f32, of: &str, all: &[Listed]) -> Column {
  let letters = |many: usize| many as f32 * letter;
  let long = |listed: &Listed| written_out(&listed.name).chars().count();
  let wide = all.iter().map(long).filter(|long| *long <= LONGEST_NAME).max();
  let code = |pieces: Vec<Piece>| rich(look, &pieces, Type::Code, Shade::Text);
  let rows = all.iter().map(|listed| {
    let text = code(Pieces::from_the_left(words).whole(&listed.text));
    let text = Column::new().flex_shrink(1.0).min_width(0.0).child(text);
    let row = Row::new().max_width(ALL).padding_left(letters(AROUND_NAME));
    if listed.name.is_empty() {
      return row.child(text);
    }
    let name = code(Pieces::from_the_left(words).named(&listed.name, listed.mark.as_deref()));
    if listed.mark.is_some() {
      let below = Row::new()
        .max_width(ALL)
        .padding_left(letters(BELOW_NAME - AROUND_NAME))
        .child(text);
      let both = Column::new().flex_shrink(1.0).min_width(0.0);
      return row.child(both.child(name).child(below));
    }
    let name = Column::new()
      .min_width(letters(wide.unwrap_or_default()))
      .max_width(WIDEST_NAME)
      .flex_shrink(0.0)
      .child(name);
    row
      .align_items(Alignment::Start)
      .spacing(letters(AROUND_NAME))
      .child(name)
      .child(text)
  });
  Column::new()
    .padding_vertical(around(line(&look.typography_style(Type::Code.wrapped()))))
    .child(code(Pieces::from_the_left(words).of(of)))
    .with_children(rows.map(Element::from))
}

fn spelled(look: &Theme, pieces: &[Piece], of: Type, shade: Shade) -> Column {
  let line = line(&look.typography_style(of.wrapped()));
  Column::new()
    .padding_vertical(around(line))
    .child(rich(look, pieces, of, shade))
}

fn rich(look: &Theme, pieces: &[Piece], of: Type, shade: Shade) -> Text {
  let style = TextStyle {
    color: look.palette_color(shade),
    ..look.typography_style(of.wrapped())
  };
  let gaps = pieces.iter().filter_map(|piece| match piece {
    Piece::Gap(says) => Some(gap(says)),
    Piece::Text(_) => None,
  });
  let spans = pieces.iter().map(|piece| match piece {
    Piece::Text(text) => RichTextSpan::new(&**text, style.clone()),
    Piece::Gap(_) => RichTextSpan::object(style.clone()),
  });
  Text::rich(spans).objects(gaps)
}

/// It does not look like text, for else an agent could write "400 spaces" itself.
fn gap(says: &str) -> Row {
  Row::new()
    .padding_horizontal(Space::Xs)
    .rounded(Radius::Sm)
    .background(Shade::Raised2)
    .child(Text::new(says).variant(Type::Caption).color(Shade::Soft).nowrap())
}

#[derive(Debug, PartialEq)]
enum Piece {
  Text(String),
  Gap(Arc<str>),
}

fn is_blank(line: &str) -> bool {
  line.chars().all(is_space)
}

fn is_space(char: char) -> bool {
  matches!(char, ' ' | '\t')
}

pub(crate) fn runs_to_the_left(char: char) -> bool {
  matches!(char,
    '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' | '\u{10800}'..='\u{10fff}'
    | '\u{1e800}'..='\u{1efff}')
}

/// A line that begins with such a letter would run to the left: a path would seem to begin with its file, and a command with
/// its end.
fn from_the_left(line: &str) -> String {
  let line = written_out(line);
  match line.contains(runs_to_the_left) {
    true => format!("{LEFT_TO_RIGHT}{line}"),
    false => line.into_owned(),
  }
}

struct Pieces<'w> {
  words: &'w Words,
  stays_left: bool,
  all: Vec<Piece>,
  text: String,
}

impl<'w> Pieces<'w> {
  fn new(words: &'w Words) -> Self {
    Self {
      words,
      stays_left: false,
      all: Vec::new(),
      text: String::new(),
    }
  }

  fn from_the_left(words: &'w Words) -> Self {
    Self {
      stays_left: true,
      ..Self::new(words)
    }
  }

  fn of(mut self, text: &str) -> Vec<Piece> {
    if text.lines().all(is_blank) {
      self.gap(match text.lines().count() {
        0 => self.words.t("approval.nothing"),
        1 if !text.ends_with('\n') => says_spaces(self.words, text),
        many => says_empty_lines(self.words, many),
      });
    } else {
      self.lines(text);
    }
    self.end();
    self.all
  }

  fn typed(mut self, text: &str) -> Vec<Piece> {
    let Some(text) = text.strip_suffix('\n') else {
      return self.of(text);
    };
    let text = text.strip_suffix('\r').unwrap_or(text);
    let (before, last) = text.split_at(text.rfind('\n').map_or(0, |at| at + 1));
    self.lines(before);
    if !before.is_empty() {
      self.text.push('\n');
    }
    self.line(last);
    self.gap(self.words.t("keys.enter"));
    self.all
  }

  /// What comes after an Enter begins a line.
  fn pressed(mut self, all: &[Typed]) -> Vec<Piece> {
    let mut all = all.iter().peekable();
    while let Some(typed) = all.next() {
      match typed {
        Typed::Text(text) => self.lines(text),
        Typed::Key(name) => {
          self.gap(written_out(name).into());
          if name == "Enter" && all.peek().is_some() {
            self.text.push('\n');
          }
        }
      }
    }
    self.end();
    self.all
  }

  fn named(mut self, name: &str, mark: Option<&str>) -> Vec<Piece> {
    self.lines(name);
    if let Some(mark) = mark {
      self.text.push(' ');
      self.gap(mark.into());
    }
    self.end();
    self.all
  }

  fn whole(mut self, text: &str) -> Vec<Piece> {
    // After this a carriage return stands only in the end of a line.
    let text = written_out(text);
    let seen = text.trim_end().len();
    let end = text[seen..].find(['\r', '\n']).map_or(text.len(), |at| seen + at);
    self.lines(&text[..end]);
    let rest = &text[end..];
    if !rest.is_empty() {
      self.gap(self.words.t_count("approval.line_ends", rest.matches('\n').count()));
    }
    let spaces: String = rest.chars().filter(|char| is_space(*char)).collect();
    if !spaces.is_empty() {
      self.gap(says_spaces(self.words, &spaces));
    }
    self.end();
    self.all
  }

  fn lines(&mut self, text: &str) {
    let mut lines = text.lines().peekable();
    let mut is_first = true;
    let mut begins = |pieces: &mut Self| {
      if !std::mem::take(&mut is_first) {
        pieces.text.push('\n');
      }
    };
    while let Some(line) = lines.next() {
      let mut same = vec![line];
      while let Some(next) = lines.next_if(|next| is_blank(line) && is_blank(next)) {
        same.push(next);
      }
      if same.len() >= MANY_LINES {
        begins(self);
        self.gap(says_empty_lines(self.words, same.len()));
        continue;
      }
      for line in same {
        begins(self);
        self.line(line);
      }
    }
  }

  fn line(&mut self, line: &str) {
    let line = match self.stays_left {
      true => from_the_left(line),
      false => written_out(line).into_owned(),
    };
    let mut rest = &*line;
    while let Some(begin) = rest.find(is_space) {
      let after = &rest[begin..];
      let end = after.find(|char| !is_space(char)).unwrap_or(after.len());
      let spaces = &after[..end];
      self.text.push_str(&rest[..begin]);
      let are_unseen = spaces.len() >= MANY_SPACES || end == after.len();
      match are_unseen {
        true => self.gap(says_spaces(self.words, spaces)),
        false => self.text.push_str(spaces),
      }
      rest = &after[end..];
    }
    self.text.push_str(rest);
  }

  fn gap(&mut self, says: Arc<str>) {
    self.end();
    self.all.push(Piece::Gap(says));
  }

  fn end(&mut self) {
    if !self.text.is_empty() {
      self.all.push(Piece::Text(std::mem::take(&mut self.text)));
    }
  }
}

fn folded_command(code: &str) -> Option<(usize, &str, &str)> {
  let (mut lines, mut first_two, mut last) = (0usize, "", "");
  let mut at = 0usize;
  for line in code.split_inclusive('\n') {
    lines += 1;
    if lines <= 2 {
      first_two = &code[..at + line.len()];
    }
    last = line;
    at += line.len();
  }
  (lines > 3).then(|| (lines - 3, first_two, last))
}

fn says_empty_lines(words: &Words, many: usize) -> Arc<str> {
  words.t_count("approval.empty_lines", many)
}

fn says_spaces(words: &Words, all: &str) -> Arc<str> {
  let tabs = all.matches('\t').count();
  let spaces = all.len() - tabs;
  let says_tabs = || words.t_count("approval.tabs", tabs);
  let says_spaces = || words.t_count("approval.spaces", spaces);
  match (spaces, tabs) {
    (_, 0) => says_spaces(),
    (0, _) => says_tabs(),
    _ => words.t_args(
      "approval.spaces_and_tabs",
      [("spaces", says_spaces()), ("tabs", says_tabs())],
    ),
  }
}

/// In lines, of which one that is only partly seen counts as one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Unseen {
  above: usize,
  below: usize,
}

impl Placed {
  fn unseen(&self, room: ElementRect) -> Unseen {
    let text = self.place.bounds();
    let (lines, begin) = match self.unpadded {
      true => ((text.height / self.line).round().max(1.0), text.y),
      false => (
        (1.0 + (text.height - height::ROW) / self.line).round().max(1.0),
        text.y + around(self.line),
      ),
    };
    let hidden = |high: f32| ((high - 0.5) / self.line).ceil().clamp(0.0, lines) as usize;
    Unseen {
      above: hidden(room.y - begin),
      below: hidden(begin + lines * self.line - room.y - room.height),
    }
  }
}

impl Unseen {
  fn of(texts: &[Placed], room: ElementRect) -> Self {
    // Those side by side begin at the same height, and the longest of them says how many lines they are.
    let mut beside = BTreeMap::<i64, Self>::new();
    for text in texts {
      let unseen = text.unseen(room);
      let most = beside.entry(text.place.y().round() as i64).or_default();
      most.above = most.above.max(unseen.above);
      most.below = most.below.max(unseen.below);
    }
    Self {
      above: beside.values().map(|unseen| unseen.above).sum(),
      below: beside.values().map(|unseen| unseen.below).sum(),
    }
  }

  fn says(self, words: &Words) -> Option<Arc<str>> {
    match self {
      Self { above: 0, below: 0 } => None,
      Self { above, below: 0 } => Some(words.t_count("approval.lines_above", above)),
      Self { below, .. } => Some(words.t_count("approval.more_lines", below)),
    }
  }
}

#[derive(Clone)]
struct RestProps {
  id: Arc<str>,
  unseen: Signal<Unseen>,
  waiting_behind: usize,
}

impl PartialEq for RestProps {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id && self.unseen.id() == other.unseen.id() && self.waiting_behind == other.waiting_behind
  }
}

/// By itself, because it renders with each line that is scrolled.
struct Rest;

impl Component for Rest {
  type Props = RestProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RestProps {
      id,
      unseen,
      waiting_behind,
    } = ctx.props::<RestProps>().clone();
    let words = Words::of(ctx);
    let says = unseen.get().says(&words).map(|says| {
      let says = Text::new(&says).variant(Type::Caption).color(Shade::Soft).nowrap();
      Element::from(in_line(says)).id(id)
    });
    Row::new()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children((waiting_behind > 0).then(|| more_wait(&words, waiting_behind)))
      .with_children(says)
  }
}
