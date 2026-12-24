use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::{IconSize, ShadowStyle};
use lurq::components::{self, Column, Row, Text, TextOverflow};
use lurq::core::{ElementRef, RectObserver, Ref, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::{TextAlign, TextStyle};
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use lurq::ui::{Button, ButtonPart, ButtonSize};
use simpleharness_link::changes::Lines;
use simpleharness_link::visible::written_out;

use crate::controls::{focus, icon_button, tip};
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::notice::object_among;
use crate::rows::{changed, cut};
use crate::sent::folds;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, icon};
use crate::words::named::{Name, names_in};
use crate::words::{self, path_that_fits};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 480.0;
const BYLINE: f32 = 16.0;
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

/// It is only as wide as it needs, and whatever holds it puts it at the right. `on_fold` and `on_file` have to be made once: with
/// others the message renders again.
pub fn your_message(
  id: &str,
  text: &str,
  is_open: bool,
  on_fold: Arc<dyn Fn() + Send + Sync>,
  on_file: Arc<dyn Fn(&str) + Send + Sync>,
) -> Element {
  let message = Message {
    id: id.into(),
    text: text.into(),
    is_open,
    on_fold,
    on_file,
  };
  Element::component_keyed::<YourMessage>(message.id.clone(), message)
}

#[derive(Clone)]
struct Message {
  id: Arc<str>,
  text: Arc<str>,
  is_open: bool,
  on_fold: Arc<dyn Fn() + Send + Sync>,
  on_file: Arc<dyn Fn(&str) + Send + Sync>,
}

impl PartialEq for Message {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.text, self.is_open) == (&other.id, &other.text, other.is_open)
      && Arc::ptr_eq(&self.on_fold, &other.on_fold)
      && Arc::ptr_eq(&self.on_file, &other.on_file)
  }
}

struct YourMessage {
  text: ElementRef,
  is_long: Signal<bool>,
  is_open: Ref<bool>,
  _measuring: RectObserver,
}

impl Component for YourMessage {
  type Props = Message;

  fn create(ctx: &mut Ctx) -> Self {
    let begins_open = ctx.props::<Message>().is_open;
    let (text, is_long, is_open) = (ElementRef::new(), ctx.signal(begins_open), Ref::new(begins_open));
    // How many lines a text has is known only once it is laid out.
    let measuring = text.add_rect_observer_before_paint({
      let (text, is_long, is_open) = (text.clone(), is_long.clone(), is_open.clone());
      move |shown| {
        if !is_open.get() {
          set(&is_long, text.text_cut() || shown.height > lines_high(MOST_LINES) + 1.0);
        }
      }
    });
    Self {
      text,
      is_long,
      is_open,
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
    self.is_open.set(is_open);
    let (names, written) = (names_in(text), written_out(text));
    let needs = ctx.app_ref().measure_text(&written, &Type::Body.style()).width;
    let bubble = Column::new().id(id.clone());
    // lurq makes what wraps only as wide as the longest of its lines.
    let bubble = match needs > WIDEST - 2.0 * Space::Md.px() {
      true => bubble.width(WIDEST).max_width(ALL),
      false => bubble.max_width(WIDEST),
    };
    let lines = match is_open {
      true => 0,
      false if is_long => FIRST_LINES,
      false => MOST_LINES,
    };
    // It holds the whole text also where it is cut, and a selection that goes on below it has all of it.
    let is_whole = is_open || !is_long;
    let shown = match names.is_empty() {
      true => Text::new(&written).variant(Type::Body.wrapped()).max_lines(lines),
      false => with_names(ctx, &message, &names, is_whole).flex_shrink(0.0),
    };
    let shown = Column::new().child(shown.selectable(true).ref_element(self.text.clone()));
    // lurq counts no lines of a text that holds elements.
    let shown = match names.is_empty() || is_whole {
      true => shown,
      false => shown.max_height(lines_high(lines)),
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
    bubble
      .padding_vertical(Space::Sm)
      .rounded(Radius::Xxl)
      .background(Shade::Raised)
      .child(Column::new().padding_horizontal(Space::Md).child(shown))
      .with_children(folding)
  }
}

fn lines_high(lines: u32) -> f32 {
  lines as f32 * Type::Body.wrapped_line()
}

/// Of a message that is cut Tab reaches no name, for it could be one that nobody sees.
fn with_names(ctx: &mut Ctx, message: &Message, names: &[Name], is_whole: bool) -> Text {
  let text = &*message.text;
  let letters = |shade: Shade| TextStyle {
    color: ctx.theme().palette_color(shade),
    ..ctx.theme().typography_style(Type::Body.wrapped())
  };
  let (plain, blue) = (letters(Shade::Text), letters(Shade::Link));
  let mut spans = Vec::new();
  let mut from = 0;
  for name in names {
    spans.push(RichTextSpan::new(
      written_out(&text[from..name.with_sign.start]),
      plain.clone(),
    ));
    spans.push(match is_folder(name) {
      true => RichTextSpan::new(written_out(&text[name.with_sign.clone()]), blue.clone()),
      false => RichTextSpan::object(object_among(&plain)),
    });
    from = name.with_sign.end;
  }
  spans.push(RichTextSpan::new(written_out(&text[from..]), plain));
  let files = names.iter().filter(|name| !is_folder(name)).enumerate();
  let files: Vec<Element> = files
    .map(|(at, name)| named_file(ctx, message, at, name, is_whole))
    .collect();
  Text::rich(spans).objects(files)
}

/// No pane shows what is in a folder.
fn is_folder(name: &Name) -> bool {
  name.path.ends_with(['/', '\\'])
}

fn named_file(ctx: &mut Ctx, message: &Message, at: usize, name: &Name, is_whole: bool) -> Element {
  let id = format!("{}-file-{at}", message.id);
  let whole = written_out(&message.text[name.with_sign.clone()]);
  let app = ctx.app_ref();
  let wide = |text: &str| app.measure_text(text, &Type::Body.style()).width;
  let short = path_that_fits(&whole, |short| wide(short) <= WIDEST - 2.0 * Space::Md.px());
  let (on_file, path) = (
    message.on_file.clone(),
    name.path.strip_prefix("./").unwrap_or(&name.path).to_owned(),
  );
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
    .on_click(Keys::of(ctx).presses().once(&id, move || on_file(&path)))
    .child(says);
  let link = Element::from(link).id(id);
  let link = match short == whole {
    true => link,
    false => tip(&whole).mount(ctx, link),
  };
  Row::new().max_width(ALL).copy_text(&whole).child(link).into()
}

pub fn byline(agent: &str, model: &str) -> Element {
  let symbol = icon(words::agent_symbol(agent)).size(IconSize::Sm).color(Shade::Soft);
  let model = (!model.is_empty()).then(|| cut(&written_out(model), Type::Label).color(Shade::Soft));
  Row::new()
    .max_width(ALL)
    .height(BYLINE)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(symbol)
    .child(cut(agent, Type::Name))
    .with_children(model)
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
  Row::new()
    .max_width(ALL)
    .spacing(Space::Sm)
    .child(
      Row::new()
        .height(LINE)
        .align_items(Alignment::Center)
        .child(icon("fold-vertical").size(IconSize::Sm).color(Shade::Soft)),
    )
    .child(
      Text::new(&says)
        .variant(Type::Label.wrapped())
        .color(Shade::Soft)
        .flex_shrink(1.0),
    )
    .into()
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
    Part::Place(_) => name(ctx, id, chat, on_open.clone()),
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

fn name(ctx: &mut Ctx, id: &str, chat: &str, on_open: Option<Arc<dyn Fn() + Send + Sync>>) -> Element {
  let Some(on_open) = on_open else {
    return cut(chat, Type::Label).color(Shade::Soft).into();
  };
  let id = format!("{id}-chat");
  let link = components::Button::empty()
    .flex_shrink(1.0)
    .min_width(0.0)
    .rounded(Radius::Sm)
    .focus_visible(|style| style.outline(focus().offset(0.0)))
    .cursor(CursorIcon::Pointer)
    .tab_index(0)
    .describe("a11y_role", "link")
    .describe("a11y_name", chat)
    .on_click(Keys::of(ctx).presses().once(&id, move || on_open()))
    .child(cut(chat, Type::Label).color(Shade::Link));
  Element::from(link).id(id)
}

/// The label becomes a tooltip only with `.mount(ctx)`.
pub fn to_the_end(words: &Words) -> Button {
  icon_button("arrow-down", &words.t("chat.to_the_end"))
    .size(ButtonSize::Md)
    .style(ButtonPart::Root, |root| {
      root
        .background(Shade::Raised)
        .foreground(Shade::Text)
        .border(Border::inside(1.0, Shade::Edge))
        .radius(Radius::Full)
        .shadow(ShadowStyle::Md)
    })
}
