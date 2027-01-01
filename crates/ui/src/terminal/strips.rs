use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::Row;
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_link::terminal::{Shell, Types};
use simpleharness_link::visible::written_out;

use super::Does;
use crate::browser::strip;
use crate::controls::{quiet, symbol};
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::rows::cut;
use crate::theme::{Space, Type};
use crate::words::agent_symbol;

#[derive(Clone)]
pub(super) struct Strip {
  pub folder: Arc<str>,
  pub shell: Shell,
  pub types: Types,
  pub screen: ElementRef,
  pub on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

impl PartialEq for Strip {
  fn eq(&self, other: &Self) -> bool {
    (&self.folder, &self.shell, &self.types) == (&other.folder, &other.shell, &other.types)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl Strip {
  pub fn is_there(&self) -> bool {
    !matches!((&self.shell, &self.types), (Shell::Works(_), Types::All))
  }
}

pub(super) struct TerminalStrip;

struct Says {
  sign: &'static str,
  pieces: Vec<Piece>,
  button: Arc<str>,
}

struct Piece {
  text: String,
  of: Of,
}

#[derive(Clone, Copy, PartialEq)]
enum Of {
  /// Somebody, whose name can be of any length.
  Name,
  Strong,
  Soft,
  Folder,
}

fn piece(of: Of, text: impl Into<String>) -> Piece {
  Piece { text: text.into(), of }
}

/// A whole sentence. Where the strong one stands in it, and where the others, is for the language.
fn sentence(parts: Vec<Part>, strong: Piece, others: &[(&str, String)]) -> Vec<Piece> {
  let mut strong = Some(strong);
  let mut pieces: Vec<Piece> = Vec::new();
  for part in parts {
    let text = match part {
      Part::Text(text) => text,
      Part::Place(place) => match others.iter().find(|(name, _)| *name == place) {
        Some((_, value)) => value.clone(),
        None => {
          pieces.extend(strong.take());
          continue;
        }
      },
    };
    match pieces.last_mut() {
      Some(last) if last.of == Of::Soft => last.text.push_str(&text),
      _ => pieces.push(piece(Of::Soft, text)),
    }
  }
  pieces
}

impl Component for TerminalStrip {
  type Props = Strip;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Strip {
      folder,
      shell,
      types,
      screen,
      on_press,
    } = ctx.props::<Strip>().clone();
    let words = Words::of(ctx);
    let (sign, pieces, button, does) = match (shell, types) {
      (Shell::Ended(code), _) => {
        let ended = piece(Of::Strong, &*words.t("terminal.strips.ended"));
        let pieces = match code {
          Some(code) => {
            let parts = words.t_parts("terminal.strips.ended_with_code");
            sentence(parts, ended, &[("code", code.to_string())])
          }
          None => vec![ended],
        };
        let button = words.t("terminal.strips.start_again");
        ("terminal", pieces, button, Does::StartAgain)
      }
      (Shell::FolderGone, _) => {
        let gone = piece(Of::Strong, &*words.t("terminal.strips.folder_gone"));
        let pieces = vec![gone, piece(Of::Folder, &*folder)];
        ("folder", pieces, words.t("common.try_again"), Does::StartAgain)
      }
      (Shell::NotStarted(told), _) => {
        let not_started = piece(Of::Strong, &*words.t("terminal.strips.not_started"));
        let pieces = vec![not_started, piece(Of::Soft, &*words.told(&told))];
        ("terminal", pieces, words.t("common.try_again"), Does::StartAgain)
      }
      (Shell::Works(_), Types::Agent(who)) => {
        let name = words.asked_by(&who).unwrap_or_else(|| who.agent.as_str().into());
        let parts = words.t_parts("terminal.strips.agent_types");
        let pieces = sentence(parts, piece(Of::Name, &*name), &[]);
        let button = words.t("terminal.strips.take_over");
        (agent_symbol(&who.agent), pieces, button, Does::TakeOver)
      }
      (Shell::Works(_), _) => {
        let agents = piece(Of::Strong, &*words.t("terminal.strips.agents"));
        let pieces = sentence(words.t_parts("terminal.strips.agents_cannot_type"), agents, &[]);
        let button = words.t("terminal.strips.give_back");
        ("users", pieces, button, Does::GiveBack)
      }
    };
    let says = Says { sign, pieces, button };
    let focus = ctx.focus_handle();
    drawn(ctx, "terminal-strip", says, move || {
      focus.focus(&screen);
      on_press(does.clone());
    })
  }
}

fn drawn(ctx: &mut Ctx, id: &'static str, says: Says, does: impl Fn() + Send + Sync + 'static) -> Row {
  let button_id = format!("{id}-button");
  let presses = Keys::of(ctx).presses().once(&button_id, does);
  let button = quiet(&says.button).size(ButtonSize::Sm).id(button_id).on_click(presses);
  let pieces = says.pieces.into_iter().map(|piece| -> Element {
    let text = written_out(piece.text.trim());
    match piece.of {
      Of::Name => cut(&text, Type::Name).name().into(),
      Of::Strong => Row::new().flex_shrink(0.0).child(cut(&text, Type::Name)).into(),
      Of::Soft => cut(&text, Type::Label).detail().into(),
      Of::Folder => cut(&text, Type::Label).detail().keeps_its_end().into(),
    }
  });
  let text = Row::new()
    .flex(1.0)
    .min_width(0.0)
    .spacing(Space::Xs)
    .align_items(Alignment::Center)
    .with_children(pieces);
  strip()
    .id(id)
    .padding_left(Space::Lg)
    .describe("a11y_role", "status")
    .child(symbol(says.sign).size(IconSize::Sm))
    .child(text)
    .child(button)
}

#[derive(Clone)]
pub struct AboveTask {
  pub on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for AboveTask {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<AboveTask> for Element {
  fn from(above: AboveTask) -> Self {
    Element::component_keyed::<TaskStrip>("terminal-of-task", above)
  }
}

struct TaskStrip;

impl Component for TaskStrip {
  type Props = AboveTask;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let on_press = ctx.props::<AboveTask>().on_press.clone();
    let words = Words::of(ctx);
    let you = piece(Of::Strong, &*words.t("terminal.strips.you"));
    let says = Says {
      sign: "terminal",
      pieces: sentence(words.t_parts("terminal.strips.you_cannot_type"), you, &[]),
      button: words.t("terminal.strips.open"),
    };
    drawn(ctx, "terminal-of-task", says, move || on_press())
  }
}
