use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::CopyEvent;
use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Row, Text, TextOverflow};
use lurq::core::{ElementRef, RectObserver, Ref, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::{TextAlign, TextStyle};
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonSize, ButtonVariant, Icon};
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;
use url::Url;

use crate::controls::{focus, tip};
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::motion::reaches;
use crate::notice::object_among;
use crate::reply::{OnPress, Pressed, leads};
use crate::rows::{changed, cut};
use crate::sent::folds;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, icon};
use crate::words::{self, path_that_fits, slash};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 480.0;
pub const BYLINE: f32 = 16.0;
const LINE: f32 = 20.0;

pub const SOON_REMOVED: f32 = 0.4;

pub const MOST_LINES: u32 = 20;
pub const FIRST_LINES: u32 = 12;

pub fn begins(words: &Words, project: &str) -> Element {
  let project = written_out(project).replace('\n', " ");
  Row::new()
    .width(ALL)
    .describe("a11y_role", "heading")
    .describe("a11y_name", words.t_args("chat.begins", [("project", &project)]))
    .child(Element::component::<Question>(Arc::from(project)))
    .into()
}

struct Question {
  room: ElementRef,
  width: Signal<f32>,
}

impl Component for Question {
  type Props = Arc<str>;

  fn create(ctx: &mut Ctx) -> Self {
    let (room, width) = (ElementRef::new(), ctx.signal(0.0));
    room.observe_rect_before_paint({
      let width = width.clone();
      move |room| set(&width, room.width)
    });
    Self { room, width }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let project = ctx.props::<Arc<str>>().clone();
    let words = Words::of(ctx);
    let asks = |project: &str| words.t_args("chat.begins", [("project", project)]);
    let shorter = shorter(ctx, &words, &project, self.width.get());
    let says = Text::new(&asks(shorter.as_deref().unwrap_or(&project)))
      .variant(Type::Large)
      .text_align(TextAlign::Center)
      .min_width(0.0)
      .flex_shrink(1.0);
    let says = match shorter {
      Some(_) => tip(&asks(&project)).mount(ctx, says),
      None => says.into(),
    };
    Row::new()
      .ref_element(self.room.clone())
      .width(ALL)
      .justify(Justify::Center)
      .child(says)
  }
}

/// lurq cuts a text at its end, and there stands the question mark.
fn shorter(ctx: &Ctx, words: &Words, project: &str, room: f32) -> Option<String> {
  let style = ctx.theme().typography_style(Type::Large);
  let fits = |text: &str| ctx.app_ref().measure_text(text, &style).width <= room;
  let parts = words.t_parts("chat.begins").into_iter();
  let after: String = parts
    .skip_while(|part| matches!(part, Part::Text(_)))
    .filter_map(|part| match part {
      Part::Text(text) => Some(text),
      Part::Place(_) => None,
    })
    .collect();
  if room == 0.0 || fits(&format!("{project}{after}")) {
    return None;
  }
  let ends: Vec<usize> = project.char_indices().map(|(at, _)| at).collect();
  let many = ends.partition_point(|end| fits(&format!("{}…{after}", &project[..*end])));
  let end = ends.get(many.saturating_sub(1)).copied().unwrap_or_default();
  Some(format!("{}…", project[..end].trim_end()))
}

/// It is only as wide as it needs, and whatever holds it puts it at the right. `on_fold` and `on_press` have to be made once: with
/// others the message renders again.
pub fn your_message(
  id: &str,
  text: &str,
  is_open: bool,
  on_fold: Arc<dyn Fn() + Send + Sync>,
  on_press: OnPress,
) -> Element {
  your_message_with_command(id, text, None, is_open, on_fold, on_press)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithCommand {
  pub name: Arc<str>,
  pub file: Option<Arc<str>>,
}

pub fn your_message_with_command(
  id: &str,
  text: &str,
  command: Option<WithCommand>,
  is_open: bool,
  on_fold: Arc<dyn Fn() + Send + Sync>,
  on_press: OnPress,
) -> Element {
  let message = Message {
    id: id.into(),
    text: text.into(),
    command,
    is_open,
    on_fold,
    on_press,
  };
  Element::component_keyed::<YourMessage>(message.id.clone(), message)
}

#[derive(Clone)]
struct Message {
  id: Arc<str>,
  text: Arc<str>,
  command: Option<WithCommand>,
  is_open: bool,
  on_fold: Arc<dyn Fn() + Send + Sync>,
  on_press: OnPress,
}

impl PartialEq for Message {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.text, &self.command, self.is_open) == (&other.id, &other.text, &other.command, other.is_open)
      && Arc::ptr_eq(&self.on_fold, &other.on_fold)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct Blue {
  id: String,
  at: Range<usize>,
  /// No pane shows what is in a folder.
  opens: Option<Pressed>,
}

impl Message {
  fn blue(&self) -> Vec<Blue> {
    let command = self.command.as_ref().and_then(|command| {
      Some(Blue {
        id: format!("{}-command", self.id),
        at: slash::written(&self.text, &command.name)?,
        opens: command.file.as_deref().map(|file| Pressed::File(file.to_owned())),
      })
    });
    let behind = command.as_ref().map_or(0, |command| command.at.end);
    let (mut files, mut pages) = (0, 0);
    let mentions = leads::mentions(&self.text, behind).into_iter().map(|(at, what)| {
      let (id, opens) = match what {
        leads::Mention::File(path) => {
          let opens = (!path.ends_with(['/', '\\'])).then(|| {
            let path = path.strip_prefix("./").unwrap_or(&path);
            Pressed::File(path.to_owned())
          });
          let id = format!("{}-file-{files}", self.id);
          files += usize::from(opens.is_some());
          (id, opens)
        }
        leads::Mention::Page(page) => {
          let id = format!("{}-page-{pages}", self.id);
          pages += 1;
          (id, Some(Pressed::Page(page)))
        }
      };
      Blue { id, at, opens }
    });
    command.into_iter().chain(mentions).collect()
  }
}

struct YourMessage {
  bubble: ElementRef,
  width: Signal<f32>,
  text: ElementRef,
  is_long: Signal<bool>,
  is_whole: Ref<bool>,
  turned: Ref<(bool, u64)>,
  /// Its text stays whole until there is no more room for that.
  folds: Arc<AtomicBool>,
  on_there: Arc<dyn Fn() + Send + Sync>,
  _measuring: RectObserver,
}

impl Component for YourMessage {
  type Props = Message;

  fn create(ctx: &mut Ctx) -> Self {
    let begins_open = ctx.props::<Message>().is_open;
    let (text, is_long, is_whole) = (ElementRef::new(), ctx.signal(begins_open), Ref::new(begins_open));
    let (folds, redraws) = (Arc::new(AtomicBool::new(false)), ctx.signal(0_u32));
    let on_there = {
      let folds = folds.clone();
      Arc::new(move || {
        if folds.swap(false, Ordering::Relaxed) {
          redraws.update(|times| *times = times.wrapping_add(1));
        }
      })
    };
    // How many lines a text has is known only once it is laid out.
    let measuring = text.add_rect_observer_before_paint({
      let (text, is_long, is_whole) = (text.clone(), is_long.clone(), is_whole.clone());
      move |shown| {
        if !is_whole.get() {
          set(&is_long, text.text_cut() || shown.height > lines_high(MOST_LINES) + 1.0);
        }
      }
    });
    let (bubble, width) = (ElementRef::new(), Signal::new(WIDEST));
    bubble.observe_rect_before_paint({
      let width = width.clone();
      move |rect| set(&width, rect.width)
    });
    Self {
      bubble,
      width,
      text,
      is_long,
      is_whole,
      turned: Ref::new((begins_open, 0)),
      folds,
      on_there,
      _measuring: measuring,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let message = ctx.props::<Message>().clone();
    let Message {
      id,
      text,
      is_open,
      on_fold,
      ..
    } = &message;
    let (is_open, on_fold) = (*is_open, on_fold.clone());
    let is_long = self.is_long.get();
    let (was_open, mut turns) = self.turned.get();
    if was_open != is_open {
      turns += 1;
      self.turned.set((is_open, turns));
      self.folds.store(!is_open, Ordering::Relaxed);
    }
    let shows_all = is_open || self.folds.load(Ordering::Relaxed);
    self.is_whole.set(shows_all);
    let (blue, written) = (message.blue(), written_out(text));
    let needs = ctx.app_ref().measure_text(&written, &Type::Body.style()).width;
    let mut bubble = Column::new().id(id.clone());
    let pages = blue.iter().filter_map(|name| match &name.opens {
      Some(Pressed::Page(page)) => Some(page),
      _ => None,
    });
    let has_page = pages.clone().next().is_some();
    let signs = pages.filter(|page| !words::is_on_this_pc(page)).count();
    let room_for_link = if has_page {
      bubble = bubble.ref_element(self.bubble.clone());
      self.width.get().max(80.0) - 2.0 * Space::Md.px()
    } else {
      0.0
    };
    // lurq makes what wraps only as wide as the longest of its lines.
    let width = needs.ceil() + signs as f32 * SIGN_WIDTH + 2.0 * Space::Md.px();
    let bubble = if has_page || width > WIDEST {
      bubble.width(width.min(WIDEST)).max_width(ALL)
    } else {
      bubble.max_width(WIDEST)
    };
    let lines = match shows_all {
      true => 0,
      false if is_long => FIRST_LINES,
      false => MOST_LINES,
    };
    // It holds the whole text also where it is cut, and a selection that goes on below it has all of it.
    let is_whole = shows_all || !is_long;
    let shown = match blue.is_empty() {
      true => Text::new(&written).variant(Type::Body.wrapped()).max_lines(lines),
      false => with_blue(ctx, &message, &blue, is_whole, room_for_link).flex_shrink(0.0),
    };
    let room = Column::new().padding_horizontal(Space::Md);
    // lurq counts no lines of a text that holds elements.
    let room = match blue.is_empty() || is_whole {
      true => room,
      false => room.max_height(lines_high(lines)),
    };
    let folding = is_long.then(|| {
      let label = if is_open {
        "common.show_less"
      } else {
        "common.show_more"
      };
      let folding = format!("{id}-more");
      let more = folds(&Words::of(ctx).t(label))
        .id(&*folding)
        .on_click(Keys::of(ctx).presses().once(&folding, move || on_fold()));
      Row::new()
        .width(ALL)
        .padding_left(Space::Sm)
        .padding_top(Space::Xs)
        .child(more)
    });
    let said = room.child(shown.selectable(true).ref_element(self.text.clone()));
    let said = match is_long {
      true => {
        let high = (!is_open).then(|| lines_high(FIRST_LINES));
        reaches("said", turns, high, said, self.on_there.clone())
      }
      false => said.into(),
    };
    bubble
      .padding_vertical(Space::Sm)
      .rounded(Radius::Xxl)
      .background(Shade::Raised)
      .child(said)
      .with_children(folding)
  }
}

pub(crate) fn lines_high(lines: u32) -> f32 {
  lines as f32 * Type::Body.wrapped_line()
}

/// Of a message that is cut Tab reaches no link, for it could be one that nobody sees.
fn with_blue(ctx: &mut Ctx, message: &Message, all: &[Blue], is_whole: bool, room: f32) -> Text {
  let text = &*message.text;
  let letters = |shade: Shade| TextStyle {
    color: ctx.theme().palette_color(shade),
    ..ctx.theme().typography_style(Type::Body.wrapped())
  };
  let (plain, blue) = (letters(Shade::Text), letters(Shade::Link));
  let mut spans = Vec::new();
  let mut links = Vec::new();
  let mut from = 0;
  for name in all {
    spans.push(RichTextSpan::new(
      written_out(&text[from..name.at.start]),
      plain.clone(),
    ));
    let whole = written_out(&text[name.at.clone()]);
    match &name.opens {
      None => spans.push(RichTextSpan::new(whole, blue.clone())),
      Some(Pressed::File(path)) => {
        spans.push(RichTextSpan::object(object_among(&plain)));
        links.push(link(ctx, message, name, path.clone(), is_whole));
      }
      Some(Pressed::Page(page)) => {
        let page = Page::new(ctx, &name.id, page, &whole, &message.on_press);
        let parts = leads::parts(ctx.app_ref(), &whole, room - page.beside_width());
        for (index, part) in parts.iter().enumerate() {
          spans.push(RichTextSpan::object(object_among(&plain)));
          links.push(page.draw(ctx, part, index, index + 1 == parts.len(), is_whole, Type::Body));
        }
      }
      Some(Pressed::PageBeside(_)) => unreachable!(),
    }
    from = name.at.end;
  }
  spans.push(RichTextSpan::new(written_out(&text[from..]), plain));
  Text::rich(spans).objects(links)
}

const SIGN_WIDTH: f32 = 20.0;

pub(crate) struct Page<'a> {
  id: &'a str,
  page: Arc<Url>,
  whole: Arc<str>,
  address: Arc<str>,
  open: ElementRef,
  beside: ElementRef,
  on_press: &'a OnPress,
}

impl<'a> Page<'a> {
  pub fn new(ctx: &mut Ctx, id: &'a str, page: &Url, whole: &str, on_press: &'a OnPress) -> Self {
    Self {
      id,
      page: Arc::new(page.clone()),
      whole: whole.into(),
      address: leads::shown(page.as_str(), ctx.app_ref()).into(),
      // The pane button moves to a different row when the address wraps. Its ref must follow it.
      open: ctx.element_ref(),
      beside: ctx.element_ref(),
      on_press,
    }
  }

  fn beside_width(&self) -> f32 {
    if words::is_on_this_pc(&self.page) {
      0.0
    } else {
      SIGN_WIDTH
    }
  }

  pub fn draw(&self, ctx: &mut Ctx, part: &str, index: usize, last: bool, is_whole: bool, of: Type) -> Element {
    let address = &self.address;
    let id = if index == 0 {
      self.id.to_owned()
    } else {
      format!("{}-part-{index}", self.id)
    };
    let says = Text::new(part)
      .variant(of)
      .nowrap()
      .text_overflow(TextOverflow::Elipsis)
      .min_width(0.0)
      .flex_shrink(1.0);
    let opens = self
      .button(ctx, &id, false, is_whole && index == 0)
      .foreground(Shade::Link)
      .hovered(|style| style.border_bottom(Border::inside(1.0, Shade::Link)))
      .min_width(0.0)
      .flex_shrink(1.0)
      .child(says);
    let mut row = Row::new()
      .max_width(ALL)
      .min_width(0.0)
      .flex_shrink(1.0)
      .align_items(Alignment::Center)
      .copy_text(part)
      .child(tip(address).mount(ctx, Element::from(opens).id(id.clone())));
    if last && !words::is_on_this_pc(&self.page) {
      let beside = Words::of(ctx).t("reply.beside");
      let id = format!("{}-beside", self.id);
      let button = self
        .button(ctx, &id, true, is_whole)
        .foreground(Shade::Soft)
        .hovered(|style| style.foreground(Shade::Text))
        .padding_left(Space::Xs)
        .child(icon("panel-right").size(IconSize::Sm));
      row = row.child(tip(&format!("{beside}\n{address}")).mount(ctx, Element::from(button).id(id)));
    }
    Element::from(row).key(id)
  }

  fn button(&self, ctx: &mut Ctx, id: &str, beside: bool, tab: bool) -> components::Button {
    let on_press = self.on_press.clone();
    let page = self.page.clone();
    let whole = self.whole.clone();
    let label = if beside {
      format!("{}\n{whole}", Words::of(ctx).t("reply.beside")).into()
    } else {
      whole.clone()
    };
    let button = components::Button::empty()
      .rounded(Radius::Sm)
      .focus_visible(|style| style.outline(focus().offset(0.0)))
      .cursor(CursorIcon::Pointer)
      .tab_index(if tab { 0 } else { -1 })
      .describe("a11y_role", "link")
      .describe("a11y_name", label)
      .on_click(Keys::of(ctx).presses().once(id, move || {
        on_press(if beside {
          Pressed::PageBeside((*page).clone())
        } else {
          Pressed::Page((*page).clone())
        })
      }));
    if !tab {
      return button;
    }
    let focus = if beside { &self.beside } else { &self.open }.clone();
    button.ref_element(focus.clone()).on_copy(move |event: CopyEvent| {
      // A drag leaves the button focused but takes away its keyboard focus ring.
      if focus.focus_visible() && !event.is_cut() {
        event.set_text(whole.to_string());
      }
    })
  }
}

fn link(ctx: &mut Ctx, message: &Message, Blue { id, at, .. }: &Blue, opens: String, is_whole: bool) -> Element {
  let whole = written_out(&message.text[at.clone()]);
  let app = ctx.app_ref();
  let wide = |text: &str| app.measure_text(text, &Type::Body.style()).width;
  let short = path_that_fits(&whole, |short| wide(short) <= WIDEST - 2.0 * Space::Md.px());
  let on_press = message.on_press.clone();
  let says = Text::new(&short)
    .variant(Type::Body.wrapped())
    .color(Shade::Link)
    .nowrap()
    .text_overflow(TextOverflow::Elipsis)
    .min_width(0.0)
    .flex_shrink(1.0);
  let link = components::Button::empty()
    .flex_shrink(1.0)
    .min_width(0.0)
    .rounded(Radius::Sm)
    .focus_visible(|style| style.outline(focus().offset(0.0)))
    .cursor(CursorIcon::Pointer)
    .tab_index(if is_whole { 0 } else { -1 })
    .describe("a11y_role", "link")
    .describe("a11y_name", &*whole)
    .on_click(
      Keys::of(ctx)
        .presses()
        .once(id, move || on_press(Pressed::File(opens.clone()))),
    )
    .child(says);
  let link = Element::from(link).id(id.clone());
  let link = match short == whole {
    true => link,
    false => tip(&whole).mount(ctx, link),
  };
  Row::new().max_width(ALL).copy_text(&whole).child(link).into()
}

pub fn byline(agent: &str, model: &str) -> Element {
  let model = (!model.is_empty()).then(|| cut(&written_out(model), Type::Label).color(Shade::Soft).into());
  named(words::agent_symbol(agent), agent, model)
}

pub(crate) fn named(symbol: &'static str, agent: &str, beside: Option<Element>) -> Element {
  let agent = (!agent.is_empty()).then(|| cut(agent, Type::Name).last());
  Row::new()
    .max_width(ALL)
    .height(BYLINE)
    .overflow_visible()
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(icon(symbol).size(IconSize::Sm).color(Shade::Soft))
    .with_children(agent)
    .with_children(beside)
    .into()
}

pub fn changes_line(
  words: &Words,
  id: &str,
  files: usize,
  lines: Lines,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  let says = words.t_count("chat.changes", files);
  let line = components::Button::empty()
    .width(ALL)
    .height(LINE)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .padding_horizontal(Space::Md)
    .rounded(Radius::Sm)
    .foreground(Shade::Soft)
    .hovered(|style| style.foreground(Shade::Text))
    .focus_visible(|style| style.outline(focus()))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", "button")
    .describe("a11y_name", says.clone())
    .on_click(move |_| on_click())
    .child(icon("file-diff").size(IconSize::Sm))
    .child(cut(&says, Type::Label).color(Shade::Text))
    .child(changed(lines))
    .child(icon("chevron-right").size(IconSize::Xs));
  Element::from(line).id(id)
}

pub fn summed_up(words: &Words, agent: &str) -> Element {
  let says = words.t_args("chat.summed_up", [("agent", &*written_out(agent))]);
  quiet_line(icon("fold-vertical"), &says, Shade::Soft).into()
}

/// Everything is as before, so it is no card as a turn that has failed. Of the button it decides only how it looks.
pub fn not_compacted(ctx: &mut Ctx, why: &str, help: Option<Button>) -> Element {
  let help = help.map(|help| help.variant(ButtonVariant::Ghost).size(ButtonSize::Sm).mount(ctx));
  let help = help.map(|help| Row::new().flex_shrink(0.0).child(help));
  let says = quiet_line(icon("circle-alert"), &written_out(why), Shade::Attention);
  Row::new()
    .max_width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .describe("a11y_role", "alert")
    .child(says.flex_shrink(1.0).min_width(0.0))
    .with_children(help)
    .into()
}

fn quiet_line(symbol: Icon, says: &str, shade: Shade) -> Row {
  let symbol = Row::new()
    .height(LINE)
    .align_items(Alignment::Center)
    .child(symbol.size(IconSize::Sm).color(shade));
  let says = Text::new(says)
    .variant(Type::Label.wrapped())
    .color(shade)
    .flex_shrink(1.0);
  Row::new().max_width(ALL).spacing(Space::Sm).child(symbol).child(says)
}

/// Without `on_open` the chat is no longer there, and its name is no link.
pub fn goes_on_from(ctx: &mut Ctx, id: &str, chat: &str, on_open: Option<Arc<dyn Fn() + Send + Sync>>) -> Element {
  let (words, chat) = (Words::of(ctx), &*written_out(chat));
  let says = words.t_parts("chat.goes_on_from").into_iter().map(|part| match &part {
    Part::Text(text) => Text::new(text.trim())
      .variant(Type::Label)
      .color(Shade::Soft)
      .nowrap()
      .into(),
    Part::Place(_) => link_or_name(ctx, id, chat, on_open.clone()),
  });
  let says: Vec<Element> = says.collect();
  let line = Row::new()
    .max_width(ALL)
    .height(LINE)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .describe("a11y_role", "group")
    .describe("a11y_name", &*words.t_args("chat.goes_on_from", [("chat", chat)]))
    .child(icon("split").size(IconSize::Sm).color(Shade::Soft))
    .with_children(says);
  Element::from(line).id(id)
}

pub(crate) fn link_or_name(
  ctx: &mut Ctx,
  id: &str,
  chat: &str,
  on_open: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Element {
  match on_open {
    Some(on_open) => small_link(ctx, format!("{id}-chat"), chat, on_open),
    None => cut(chat, Type::Label).color(Shade::Soft).into(),
  }
}

pub fn file_link(ctx: &mut Ctx, id: &str, path: &str, on_open: Arc<dyn Fn() + Send + Sync>) -> Element {
  let line = Row::new().max_width(ALL).height(LINE).align_items(Alignment::Center);
  let link = small_link(ctx, id.to_owned(), &written_out(path), on_open);
  line.overflow_visible().child(link).into()
}

fn small_link(ctx: &mut Ctx, id: String, name: &str, on_open: Arc<dyn Fn() + Send + Sync>) -> Element {
  let link = components::Button::empty()
    .flex_shrink(1.0)
    .min_width(0.0)
    .rounded(Radius::Sm)
    .focus_visible(|style| style.outline(focus().offset(0.0)))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", "link")
    .describe("a11y_name", name)
    .on_click(Keys::of(ctx).presses().once(&id, move || on_open()))
    .child(cut(name, Type::Label).color(Shade::Link));
  Element::from(link).id(id)
}
