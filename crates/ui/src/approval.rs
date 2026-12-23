use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::MouseEvent;
use lurq::app::theme::IconSize;
use lurq::app::window::WindowHandle;
use lurq::components::{self, Column, Row, ScrollVertical, Text};
use lurq::core::{ElementRect, ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ScrollState};
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonPart, ButtonSize, Icon, Menu, MenuPart, current_theme};
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::clock::Clock;
use crate::controls::{focus, main, plain};
use crate::keys::{Listening, on_page};
use crate::menu::{self, Handle, item, note};
use crate::question::{Height, HeightProps};
use crate::rows::changed;
use crate::signals::set;
use crate::theme::{NOT_NOW, Radius, Shade, Space, Type, height};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);
const MARK: f32 = 14.0;
const ARROW: f32 = 24.0;
const CHEVRON: f32 = 12.0;
const BETWEEN: (f32, f32) = (1.0, 16.0);
const MENU: f32 = 260.0;

/// With less room than this what is asked goes below what stands before it.
const LEAST_OF_ALL: f32 = 240.0;
const LEAST_OF_ONE: f32 = 160.0;

const LEADING: f32 = 1.5;

/// In milliseconds.
const TO_SEE_IT: u64 = 500;

/// Fewer can be an indentation.
const MANY_SPACES: usize = 17;
const MANY_LINES: usize = 3;

const LEFT_TO_RIGHT: char = '\u{200e}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Allow,
  Deny,
  /// Its place in [`Approval::offers`].
  Offer(usize),
  /// The place in [`Approval::wants`] of what the link belongs to.
  Link(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
  Code(String),
  Link(String),
  Words(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
  pub verb: String,
  pub about: About,
  pub beside: Vec<String>,
  pub lines: Option<Lines>,
  /// In bytes.
  pub left_out: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
  pub says: String,
  pub detail: Option<String>,
  pub note: Option<String>,
}

#[derive(Clone)]
pub struct Approval {
  /// The next one in the same place keeps it, so that the focus stays on its button.
  pub id: Arc<str>,
  /// By this the row knows that it is another one.
  pub number: u64,
  pub agent: String,
  /// Only of a helper, such as "DeepSeek, for Claude Code".
  pub asked_by: Option<String>,
  pub wants: Arc<[Want]>,
  pub offers: Arc<[Offer]>,
  pub can_be_allowed: bool,
  /// What was pressed, while the answer is on its way.
  pub answering: Option<Press>,
  pub refused: Option<String>,
  /// Is given the number of the one that was on the screen. Made once, in `create`: a new one in each `render` would render
  /// the row each time.
  pub on_press: Arc<dyn Fn(u64, Press) + Send + Sync>,
}

impl PartialEq for Approval {
  fn eq(&self, other: &Self) -> bool {
    self.asks_the_same(other)
      && (&self.id, self.can_be_allowed) == (&other.id, other.can_be_allowed)
      && (self.answering, &self.refused) == (other.answering, &other.refused)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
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
      && (&self.wants, &self.offers) == (&other.wants, &other.offers)
  }

  fn part(&self, name: &str) -> String {
    format!("{}-{name}", self.id)
  }
}

/// A press can have been meant for what was there before.
#[derive(Clone)]
struct Guard {
  clock: Clock,
  seen: Arc<Mutex<Seen>>,
}

struct Seen {
  approval: Approval,
  look: u64,
  since: u64,
  is_laid_out: bool,
  pressed_at_look: Option<u64>,
  content: ElementRef,
}

impl Guard {
  fn new(clock: Clock, approval: Approval) -> Self {
    let seen = Seen {
      approval,
      look: 0,
      since: clock.now(),
      is_laid_out: false,
      pressed_at_look: None,
      content: ElementRef::new(),
    };
    Self {
      clock,
      seen: Arc::new(Mutex::new(seen)),
    }
  }

  fn seen(&self) -> MutexGuard<'_, Seen> {
    self.seen.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn has_changed_to(&self, approval: &Approval) -> bool {
    let now = self.clock.now();
    let mut seen = self.seen();
    let can_now = approval.can_be_allowed && !seen.approval.can_be_allowed;
    let is_new = can_now || !seen.approval.asks_the_same(approval);
    seen.approval = approval.clone();
    if is_new {
      seen.look += 1;
      seen.since = now;
      seen.is_laid_out = false;
      seen.content = ElementRef::new();
    }
    is_new
  }

  /// The time counts from here, for a very long text takes some to be laid out.
  fn is_laid_out(&self) {
    let now = self.clock.now();
    let mut seen = self.seen();
    if !seen.is_laid_out {
      seen.is_laid_out = true;
      seen.since = now;
    }
  }

  fn is_seen(&self, seen: &Seen) -> bool {
    let passed = self.clock.now().checked_sub(seen.since);
    // The clock of a computer can be set back.
    passed.is_none_or(|passed| passed >= TO_SEE_IT)
  }

  fn goes_down(&self) {
    let mut seen = self.seen();
    seen.pressed_at_look = self.is_seen(&seen).then_some(seen.look);
  }

  fn click(&self, press: Press, event: &MouseEvent) {
    let mut seen = self.seen();
    let pressed = seen.pressed_at_look.take();
    if event.from_keyboard || pressed == Some(seen.look) {
      self.tell(seen, press);
    }
  }

  fn press(&self, press: Press) {
    self.tell(self.seen(), press);
  }

  fn tell(&self, seen: MutexGuard<'_, Seen>, press: Press) {
    let approval = &seen.approval;
    let is_free = approval.answering.is_none() && self.is_seen(&seen);
    let can = match press {
      Press::Link(_) => true,
      Press::Deny => is_free,
      Press::Allow | Press::Offer(_) => is_free && approval.can_be_allowed,
    };
    if !can {
      return;
    }
    let (number, on_press) = (approval.number, approval.on_press.clone());
    drop(seen);
    on_press(number, press);
  }
}

struct Asking {
  guard: Guard,
  _key: Listening,
  menu: Handle,
  high: Signal<f32>,
  scrolls: Signal<bool>,
  unseen: Signal<Unseen>,
  scrolled: ScrollState,
  row: ElementRef,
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
        guard.press(Press::Allow);
        true
      })
    };
    Self {
      guard,
      _key: key,
      menu: Handle::new(ctx),
      high: ctx.signal(window.info().logical_height()),
      scrolls: ctx.signal(false),
      unseen: Signal::new(Unseen::default()),
      scrolled: ScrollState::new(),
      row: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let approval = ctx.props::<Approval>().clone();
    if self.guard.has_changed_to(&approval) {
      self.menu.close();
      self.scrolled.set_scroll_pending(0.0, 0.0);
    }
    let who = approval.asked_by.as_ref().unwrap_or(&approval.agent);
    let symbol = Icon::new(words::agent_symbol(&approval.agent))
      .size(IconSize::Sm)
      .color(Shade::Text);
    let mark = Row::new()
      .size(MARK, height::ROW)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .child(symbol);
    let asked = Row::new()
      .width(ALL)
      .flex_shrink(1.0)
      .align_items(Alignment::Start)
      .child(mark)
      .child(self.body(ctx, &approval))
      .child(self.side(ctx, &approval));
    let refused = approval.refused.as_deref().map(|why| {
      Column::new()
        .padding_left(MARK + Space::Sm.px())
        .padding_vertical(Space::Xs)
        .describe("a11y_role", "alert")
        .child(
          Text::new(&written_out(why))
            .variant(Type::Label.wrapped())
            .color(Shade::Attention),
        )
    });
    Column::new()
      .id(&*approval.id)
      .ref_element(self.row.clone())
      .width(ALL)
      .max_height(self.high.get() / 2.0)
      .padding(Space::Sm)
      .padding_left(Space::Md)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .describe("a11y_role", "group")
      .describe("a11y_name", format!("{} asks you to allow this", written_out(who)))
      .child(asked)
      .with_children(refused)
      .child(ctx.mount::<Height>(HeightProps(self.high.clone())))
  }
}

impl Asking {
  fn body(&self, ctx: &mut Ctx, approval: &Approval) -> Element {
    let (room, content) = (ctx.element_ref(), self.guard.seen().content.clone());
    for part in [&room, &content] {
      let (guard, scrolls, unseen) = (self.guard.clone(), self.scrolls.clone(), self.unseen.clone());
      let (room, content) = (room.clone(), content.clone());
      part.observe_rect_before_paint(move |_| {
        guard.is_laid_out();
        set(&scrolls, content.height() > room.height() + 0.5);
        set(&unseen, Unseen::of(content.bounds(), room.bounds()));
      });
    }
    let asked_by = approval
      .asked_by
      .as_deref()
      .map(|asked_by| in_front(spelled(asked_by, Type::Label, Shade::Text)));
    let wants = approval.wants.iter().enumerate();
    let wants = Column::new()
      .flex_full(1.0, 0.0, Some(LEAST_OF_ALL))
      .with_children(wants.map(|(at, want)| self.want(approval, at, want)));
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
        .describe("a11y_name", "What is asked");
    }
    Element::from(body).id(approval.part("body"))
  }

  fn want(&self, approval: &Approval, at: usize, want: &Want) -> Row {
    let verb = Text::new(&want.verb).variant(Type::Label).color(Shade::Soft).nowrap();
    let about: Element = match &want.about {
      About::Code(code) => spelled(code, Type::Code, Shade::Text).into(),
      About::Words(words) => spelled(words, Type::Label, Shade::Text).into(),
      About::Link(name) => {
        let guard = self.guard.clone();
        let link = components::Button::empty()
          .rounded(Radius::Sm)
          .focus_visible(|style| style.outline(focus()))
          .cursor(CursorIcon::Pointer)
          .tab_index(0)
          .describe("a11y_role", "link")
          .describe("a11y_name", &*written_out(name))
          .on_click(move |_| guard.press(Press::Link(at)))
          .child(spelled(name, Type::Label, Shade::Link).flex_shrink(1.0));
        Element::from(link).id(approval.part(&format!("link-{at}")))
      }
    };
    let beside = want
      .beside
      .iter()
      .map(|says| Element::from(spelled(says, Type::Label, Shade::Soft)));
    let lines = want.lines.map(|lines| in_line(changed(lines)).into());
    let left_out = want.left_out.map(|bytes| {
      let says = format!("{} left out, too large to be shown", words::size(bytes));
      spelled(&says, Type::Label, Shade::Attention).into()
    });
    let about = [about].into_iter().chain(beside).chain(lines).chain(left_out);
    let about = Row::new()
      .flex_full(1.0, 0.0, Some(LEAST_OF_ONE))
      .wrap()
      .align_items(Alignment::Start)
      .with_children(about.map(in_front));
    Row::new()
      .wrap()
      .width(ALL)
      .align_items(Alignment::Start)
      .child(in_front(in_line(verb)))
      .child(about)
  }

  fn side(&self, ctx: &mut Ctx, approval: &Approval) -> Column {
    let is_busy = approval.answering.is_some();
    let denies = approval.answering == Some(Press::Deny);
    let deny = plain("Deny")
      .size(ButtonSize::Sm)
      .id(approval.part("deny"))
      .loading(denies)
      .disabled(is_busy && !denies);
    let allow = main("Allow")
      .size(ButtonSize::Sm)
      .id(approval.part("allow"))
      .loading(is_busy && !denies)
      .disabled(denies || !approval.can_be_allowed)
      .style(ButtonPart::Root, |style| {
        style.opacity(1.0).corners(Radius::Lg, 0.0, 0.0, Radius::Lg)
      });
    let arrow = self
      .menu
      .on(main("What else to allow"))
      .size(ButtonSize::Sm)
      .icon("chevron-down")
      .icon_only(true)
      .id(approval.part("offers"))
      .disabled(is_busy || !approval.can_be_allowed)
      .style(ButtonPart::Root, |style| {
        style
          .opacity(1.0)
          .width(ARROW)
          .corners(0.0, Radius::Lg, Radius::Lg, 0.0)
      })
      .style(ButtonPart::Icon, |style| style.square(CHEVRON))
      .mount(ctx);
    let (width, height) = BETWEEN;
    let mut allows = Row::new()
      .align_items(Alignment::Center)
      .rounded(Radius::Lg)
      .background(Shade::Strong)
      .child(self.meant(allow, Press::Allow))
      .child(Row::new().size(width, height).background(Shade::OnStrongLine))
      .child(arrow);
    if is_busy || !approval.can_be_allowed {
      allows = allows.opacity(NOT_NOW);
    }
    let buttons = Row::new()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(self.meant(deny, Press::Deny))
      .child(allows);
    let rest = ctx.mount::<Rest>(RestProps {
      id: approval.part("rest").into(),
      unseen: self.unseen.clone(),
    });
    Column::new()
      .align_items(Alignment::End)
      .child(buttons)
      .child(rest)
      .child(self.offers(approval))
  }

  fn meant(&self, button: Button, press: Press) -> Row {
    let (down, click) = (self.guard.clone(), self.guard.clone());
    Row::new()
      .on_mouse_down(move |_: MouseEvent| down.goes_down())
      .child(button.on_click(move |event: MouseEvent| click.click(press, &event)))
  }

  fn offers(&self, approval: &Approval) -> Menu {
    let presses = |press: Press| {
      let guard = self.guard.clone();
      move || guard.press(press)
    };
    let once = item("Allow once")
      .shortcut("Ctrl+Enter")
      .id(approval.part("once"))
      .on_select(presses(Press::Allow));
    let mut menu = menu::menu(&self.menu)
      .placed_by(self.row.clone())
      .placement(Placement::TopEnd)
      .offset(Space::Md)
      .cross_offset(-Space::Sm.px())
      .style(MenuPart::Panel, |style| style.width(MENU))
      .item(once);
    for (at, offer) in approval.offers.iter().enumerate() {
      let (guard, takes) = (self.guard.clone(), presses(Press::Offer(at)));
      let mut entry = item(&written_out(&offer.says))
        .id(approval.part(&format!("offer-{at}")))
        .on_select(takes)
        // The key beside "Allow once" allows once here as well.
        .on_open_aside(move |event: MouseEvent| {
          guard.press(match event.from_keyboard {
            true => Press::Allow,
            false => Press::Offer(at),
          });
        });
      if let Some(detail) = &offer.detail {
        entry = entry.detail(&written_out(detail));
      }
      menu = menu.item(entry).children(offer.note.as_deref().map(note));
    }
    menu
  }
}

/// The gap is its own, for that of a row that wraps would be between its lines as well.
fn in_front(what: impl Into<Element>) -> Column {
  Column::new().max_width(ALL).padding_right(Space::Sm).child(what)
}

fn in_line(what: impl Into<Element>) -> Row {
  Row::new()
    .height(height::ROW)
    .align_items(Alignment::Center)
    .child(what)
}

fn line(of: Type) -> f32 {
  LEADING * of.size()
}

fn spelled(text: &str, of: Type, shade: Shade) -> Column {
  let look = current_theme();
  let style = TextStyle {
    color: look.palette_color(shade),
    ..look.typography_style(of.wrapped())
  };
  let pieces = pieces(text, of == Type::Code);
  let gaps = pieces.iter().filter_map(|piece| match piece {
    Piece::Gap(says) => Some(gap(says)),
    Piece::Text(_) => None,
  });
  let spans = pieces.iter().map(|piece| match piece {
    Piece::Text(text) => RichTextSpan::new(&**text, style.clone()),
    Piece::Gap(_) => RichTextSpan::object(style.clone()),
  });
  Column::new()
    .padding_vertical((height::ROW - line(of)) / 2.0)
    .child(Text::rich(spans).objects(gaps))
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
  Gap(String),
}

fn pieces(text: &str, is_code: bool) -> Vec<Piece> {
  let is_blank = |line: &str| line.chars().all(is_space);
  let mut pieces = Pieces {
    is_code,
    ..Pieces::default()
  };
  let mut lines = text.lines().peekable();
  let mut is_first = true;
  while let Some(line) = lines.next() {
    if !std::mem::take(&mut is_first) {
      pieces.text.push('\n');
    }
    let mut blank = Vec::new();
    if is_blank(line) {
      blank.push(line);
      while let Some(line) = lines.next_if(|line| is_blank(line)) {
        blank.push(line);
      }
    }
    match blank.len() {
      0 => pieces.line(line),
      many if many >= MANY_LINES => pieces.gap(words::count(many, "empty line", "empty lines")),
      _ => {
        for (at, line) in blank.into_iter().enumerate() {
          if at > 0 {
            pieces.text.push('\n');
          }
          pieces.line(line);
        }
      }
    }
  }
  pieces.end();
  pieces.all
}

fn is_space(char: char) -> bool {
  matches!(char, ' ' | '\t')
}

fn runs_to_the_left(char: char) -> bool {
  matches!(char,
    '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' | '\u{10800}'..='\u{10fff}'
    | '\u{1e800}'..='\u{1efff}')
}

#[derive(Default)]
struct Pieces {
  is_code: bool,
  all: Vec<Piece>,
  text: String,
}

impl Pieces {
  fn line(&mut self, line: &str) {
    let line = written_out(line);
    // With such a letter at its begin the whole line would run to the left, and a command would seem to begin with its end.
    if self.is_code && line.contains(runs_to_the_left) {
      self.text.push(LEFT_TO_RIGHT);
    }
    let mut rest = &*line;
    while let Some(begin) = rest.find(is_space) {
      let after = &rest[begin..];
      let end = after.find(|char| !is_space(char)).unwrap_or(after.len());
      let spaces = &after[..end];
      self.text.push_str(&rest[..begin]);
      match says_spaces(spaces) {
        Some(says) => self.gap(says),
        None => self.text.push_str(spaces),
      }
      rest = &after[end..];
    }
    self.text.push_str(rest);
  }

  fn gap(&mut self, says: String) {
    self.end();
    self.all.push(Piece::Gap(says));
  }

  fn end(&mut self) {
    if !self.text.is_empty() {
      self.all.push(Piece::Text(std::mem::take(&mut self.text)));
    }
  }
}

fn says_spaces(spaces: &str) -> Option<String> {
  if spaces.len() < MANY_SPACES {
    return None;
  }
  let tabs = spaces.matches('\t').count();
  let says = [(spaces.len() - tabs, "space", "spaces"), (tabs, "tab", "tabs")];
  let says = says.into_iter().filter(|(many, ..)| *many > 0);
  let says: Vec<String> = says.map(|(many, one, more)| words::count(many, one, more)).collect();
  Some(says.join(" and "))
}

/// In lines, of which one that is only partly seen counts as one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Unseen {
  above: usize,
  below: usize,
}

impl Unseen {
  fn of(content: ElementRect, room: ElementRect) -> Self {
    let line = line(Type::Code);
    let around = (height::ROW - line) / 2.0;
    let lines = |hidden: f32| ((hidden - around - 0.5) / line).ceil().max(0.0) as usize;
    Self {
      above: lines(room.y - content.y),
      below: lines(content.y + content.height - room.y - room.height),
    }
  }

  fn says(self) -> Option<String> {
    match self {
      Self { above: 0, below: 0 } => None,
      Self { above, below: 0 } => Some(words::count(above, "line above", "lines above")),
      Self { below, .. } => Some(words::count(below, "more line", "more lines")),
    }
  }
}

#[derive(Clone)]
struct RestProps {
  id: Arc<str>,
  unseen: Signal<Unseen>,
}

impl PartialEq for RestProps {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id && self.unseen.id() == other.unseen.id()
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
    let RestProps { id, unseen } = ctx.props::<RestProps>().clone();
    let says = unseen.get().says().map(|says| {
      let says = Text::new(&says).variant(Type::Caption).color(Shade::Soft).nowrap();
      Element::from(in_line(says)).id(id)
    });
    Row::new().with_children(says)
  }
}
