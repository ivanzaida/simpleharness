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
use crate::i18n::Words;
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
  name: Arc<str>,
  /// Of somebody, and so of any length.
  is_a_name: bool,
  detail: Option<Arc<str>>,
  button: Arc<str>,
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
    let (says, does) = match (shell, types) {
      (Shell::Ended(code), _) => {
        let says = Says {
          sign: "terminal",
          name: words.t("terminal.strips.ended"),
          is_a_name: false,
          detail: code.map(|code| words.t_args("terminal.strips.with_code", [("code", code.to_string())])),
          button: words.t("terminal.strips.start_again"),
        };
        (says, Does::StartAgain)
      }
      (Shell::FolderGone, _) => {
        let says = Says {
          sign: "folder",
          name: words.t("terminal.strips.folder_gone"),
          is_a_name: false,
          detail: Some(folder),
          button: words.t("common.try_again"),
        };
        (says, Does::StartAgain)
      }
      (Shell::NotStarted(told), _) => {
        let says = Says {
          sign: "terminal",
          name: words.t("terminal.strips.not_started"),
          is_a_name: false,
          detail: Some(words.told(&told)),
          button: words.t("common.try_again"),
        };
        (says, Does::StartAgain)
      }
      (Shell::Works(_), Types::Agent(who)) => {
        let says = Says {
          sign: agent_symbol(&who.agent),
          name: words.asked_by(&who).unwrap_or_else(|| who.agent.as_str().into()),
          is_a_name: true,
          detail: Some(words.t("terminal.strips.types")),
          button: words.t("terminal.strips.take_over"),
        };
        (says, Does::TakeOver)
      }
      (Shell::Works(_), _) => {
        let says = Says {
          sign: "users",
          name: words.t("terminal.strips.agents"),
          is_a_name: false,
          detail: Some(words.t("terminal.strips.cannot_type")),
          button: words.t("terminal.strips.give_back"),
        };
        (says, Does::GiveBack)
      }
    };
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
  let name = cut(&written_out(&says.name), Type::Name);
  let name: Element = match says.is_a_name {
    true => name.name().into(),
    false => Row::new().flex_shrink(0.0).child(name).into(),
  };
  let detail = says.detail.map(|detail| {
    let detail = cut(&written_out(&detail), Type::Label).detail();
    if says.sign == "folder" {
      detail.keeps_its_end()
    } else {
      detail
    }
  });
  let text = Row::new()
    .flex(1.0)
    .min_width(0.0)
    .spacing(Space::Xs)
    .align_items(Alignment::Center)
    .child(name)
    .with_children(detail);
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
  /// Made once, in `create`.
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
    let says = Says {
      sign: "terminal",
      name: words.t("terminal.strips.you"),
      is_a_name: false,
      detail: Some(words.t("terminal.strips.cannot_type")),
      button: words.t("terminal.strips.open"),
    };
    drawn(ctx, "terminal-of-task", says, move || on_press())
  }
}
