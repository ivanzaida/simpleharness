use std::fmt::Write;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{self, Column, Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element};
use simpleharness_link::memory::{Background, Memory, SaidBefore, Written};
use simpleharness_link::question::ProposedPlan;
use simpleharness_link::visible::written_out;

use crate::controls::focus;
use crate::copy::copy;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::motion::{HoldsStill, unfolds};
use crate::reply::{OnPress, Reply};
use crate::theme::{Radius, Shade, Space, Type};

const ALL: Dimension = Dimension::Pct(100.0);
const FIRST_FILES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unfolded {
  pub words: bool,
  pub files: bool,
}

/// What of it is empty is left out.
#[derive(Clone)]
pub struct Opened {
  pub id: Arc<str>,
  pub memory: Arc<Memory>,
  pub unfolded: Signal<Unfolded>,
  /// Made once, in `create`.
  pub on_link: OnPress,
}

impl PartialEq for Opened {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.memory) == (&other.id, &other.memory)
      && self.unfolded.id() == other.unfolded.id()
      && Arc::ptr_eq(&self.on_link, &other.on_link)
  }
}

impl From<Opened> for Element {
  fn from(opened: Opened) -> Self {
    Element::component_keyed::<Frame>(opened.id.clone(), opened)
  }
}

struct Frame {
  words: ElementRef,
  files: ElementRef,
  holds: Option<HoldsStill>,
}

impl Component for Frame {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      words: ElementRef::new(),
      files: ElementRef::new(),
      holds: ctx.use_context(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened>().clone();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let unfolded = opened.unfolded.get();
    let memory = &opened.memory;
    let mut parts = Vec::new();
    if !memory.said.is_empty() || memory.left_out > 0 {
      parts.push(section(
        &words.t("memory.said"),
        vec![opened.said(
          &words,
          |says| {
            let turns = |unfolded: &mut Unfolded| unfolded.words = !unfolded.words;
            self.folds(&opened, &keys, ("earlier", says), (unfolded.words, &self.words), turns)
          },
          unfolded.words,
        )],
      ));
    }
    if let Some(ProposedPlan { title, plan }) = &memory.plan {
      let plan = vec![text(title, Shade::Text), opened.in_markdown("plan", plan)];
      parts.push(section(&words.t("memory.plan"), plan));
    }
    if let Some(goal) = &memory.goal {
      parts.push(section(&words.t("memory.goal"), vec![text(goal, Shade::Text)]));
    }
    if !memory.changed_files.is_empty() {
      parts.push(section(
        &words.t("memory.files"),
        vec![opened.files(
          &words,
          |says| {
            let turns = |unfolded: &mut Unfolded| unfolded.files = !unfolded.files;
            self.folds(&opened, &keys, ("files", says), (unfolded.files, &self.files), turns)
          },
          unfolded.files,
        )],
      ));
    }
    if !memory.background.is_empty() {
      let all = memory
        .background
        .iter()
        .map(|works| text(&background(&words, works), Shade::Text));
      parts.push(section(&words.t("memory.background"), all.collect()));
    }
    for (name, written) in written(&memory.written) {
      if !written.is_empty() {
        parts.push(section(
          &words.t(heading(name)),
          vec![opened.in_markdown(name, written)],
        ));
      }
    }
    let copies = copy(&opened.part("copy"), as_text(&words, memory).into());
    let parts = Column::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(Space::Md)
      .with_children(parts);
    Row::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Start)
      .padding_left(Space::Lg)
      .padding_right(Space::Md)
      .padding_vertical(Space::Md)
      .rounded(Radius::Xl)
      .border_inside(1.0, Shade::Line)
      .child(parts)
      .child(copies)
      .id(&*opened.id)
  }
}

impl Opened {
  fn part(&self, name: &str) -> String {
    format!("{}-{name}", self.id)
  }

  fn in_markdown(&self, name: &str, written: &str) -> Element {
    let written = Reply {
      id: self.part(name).into(),
      text: written.into(),
      grows: false,
      on_press: self.on_link.clone(),
    };
    written.small()
  }

  fn said(&self, words: &Words, folds: impl Fn(&str) -> Element, is_unfolded: bool) -> Element {
    let Memory { said, left_out, .. } = &*self.memory;
    let hidden = said.len().saturating_sub(1) + left_out;
    let (last, earlier) = match said.split_last() {
      Some((last, earlier)) => (Some(last), earlier),
      None => (None, &said[..]),
    };
    let shown = |said: &SaidBefore| text(&message(words, said), Shade::Text);
    let all = is_unfolded.then(|| {
      let left_out = (*left_out > 0).then(|| text(&words.t_count("memory.left_out", *left_out), Shade::Soft));
      left_out.into_iter().chain(earlier.iter().map(shown)).collect()
    });
    let button = match is_unfolded {
      true => Some(folds(&words.t("common.show_less"))),
      false => (hidden > 0).then(|| folds(&words.t_count("memory.said_earlier", hidden))),
    };
    behind(all, last.map(shown).into_iter().chain(button))
  }

  fn files(&self, words: &Words, folds: impl Fn(&str) -> Element, is_unfolded: bool) -> Element {
    let files = &self.memory.changed_files;
    let all = is_unfolded.then(|| files.iter().map(|path| text(path, Shade::Text)).collect());
    if is_unfolded {
      return behind(all, [folds(&words.t("common.show_less"))]);
    }
    let names: Vec<_> = files.iter().take(FIRST_FILES).map(|path| name_of(path)).collect();
    let names = names.join(", ");
    let shown = match files.len().saturating_sub(FIRST_FILES) {
      0 => text(&names, Shade::Text),
      more => {
        let args = [("files", names), ("count", words.number(more).to_string())];
        folds(&words.t_args("memory.files_and_more", args))
      }
    };
    behind(all, [shown])
  }
}

impl Frame {
  fn folds(
    &self,
    opened: &Opened,
    keys: &Keys,
    (name, says): (&str, &str),
    (is_unfolded, at): (bool, &ElementRef),
    turns: fn(&mut Unfolded),
  ) -> Element {
    let (id, unfolded) = (opened.part(name), opened.unfolded.clone());
    let control = keys.presses().control(&id);
    let (holds, folds) = (self.holds.clone(), at.clone());
    let says = written_out(says);
    let line = components::Button::empty()
      .max_width(ALL)
      .rounded(Radius::Sm)
      .foreground(Shade::Text)
      .focus_visible(|style| style.outline(focus()))
      .cursor(CursorIcon::Pointer)
      .tab_index(0)
      .describe("a11y_role", "button")
      .describe("a11y_name", &*says)
      .describe("a11y_expanded", if is_unfolded { "true" } else { "false" })
      .on_click(move |_| {
        if control.hears() {
          match &holds {
            Some(holds) if is_unfolded => holds.folds(&folds),
            Some(holds) => holds.reads_on(),
            None => {}
          }
          unfolded.update(turns);
        }
      })
      .child(Text::new(&says).variant(Type::Label.wrapped()).flex_shrink(1.0));
    let line = Element::from(line).id(id);
    Column::new().max_width(ALL).ref_element(at.clone()).child(line).into()
  }
}

fn behind(all: Option<Vec<Element>>, always: impl IntoIterator<Item = Element>) -> Element {
  let spaced = |rows: Vec<Element>| {
    Column::new()
      .width(ALL)
      .spacing(Space::Xxs)
      .align_items(Alignment::Start)
      .with_children(rows)
  };
  let all = all.map(|all| spaced(all).padding_bottom(Space::Xxs).into());
  Column::new()
    .width(ALL)
    .overflow_visible()
    .child(unfolds("all", all))
    .child(spaced(always.into_iter().collect()))
    .into()
}

fn section(heading: &str, inside: Vec<Element>) -> Element {
  let heading = Text::new(heading).variant(Type::Label.wrapped()).color(Shade::Soft);
  Column::new()
    .width(ALL)
    .spacing(Space::Xxs)
    .align_items(Alignment::Start)
    .child(heading)
    .with_children(inside)
    .into()
}

fn text(says: &str, shade: Shade) -> Element {
  Text::new(&written_out(says))
    .variant(Type::Label.wrapped())
    .color(shade)
    .selectable(true)
    .into()
}

fn message(words: &Words, said: &SaidBefore) -> String {
  let pictures = (!said.pictures.is_empty()).then(|| words.t_count("memory.pictures", said.pictures.len()));
  let text = Some(&*said.text).filter(|text| !text.trim().is_empty());
  text
    .into_iter()
    .chain(pictures.as_deref())
    .collect::<Vec<_>>()
    .join("\n")
}

fn background(words: &Words, works: &Background) -> Arc<str> {
  match works {
    Background::Task { command, .. } => words.t_args("memory.task", [("command", &**command)]),
    Background::Helper { name, agent, .. } => words.t_args("memory.helper", [("name", &**name), ("agent", &**agent)]),
  }
}

fn name_of(path: &str) -> &str {
  path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn written(written: &Written) -> [(&'static str, &str); 4] {
  [
    ("decided", &written.decided),
    ("did_not_work", &written.did_not_work),
    ("found_out", &written.found_out),
    ("stands", &written.stands),
  ]
}

fn heading(name: &str) -> &'static str {
  match name {
    "decided" => "memory.decided",
    "did_not_work" => "memory.did_not_work",
    "found_out" => "memory.found_out",
    _ => "memory.stands",
  }
}

fn as_text(words: &Words, memory: &Memory) -> String {
  let mut whole = String::new();
  let mut part = |name: &str, says: &str| {
    if !says.is_empty() {
      let gap = if whole.is_empty() { "" } else { "\n\n" };
      let _ = write!(whole, "{gap}## {}\n\n{says}", words.t(name));
    }
  };
  let left_out = (memory.left_out > 0).then(|| words.t_count("memory.left_out", memory.left_out).to_string());
  let said = memory.said.iter().map(|said| message(words, said));
  part(
    "memory.said",
    &left_out.into_iter().chain(said).collect::<Vec<_>>().join("\n\n"),
  );
  if let Some(ProposedPlan { title, plan }) = &memory.plan {
    part("memory.plan", &format!("{title}\n\n{plan}"));
  }
  part("memory.goal", memory.goal.as_deref().unwrap_or_default());
  part("memory.files", &memory.changed_files.join("\n"));
  let works = memory.background.iter().map(|works| background(words, works));
  part("memory.background", &works.collect::<Vec<_>>().join("\n"));
  for (name, says) in written(&memory.written) {
    part(heading(name), says);
  }
  whole
}
