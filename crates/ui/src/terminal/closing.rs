use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::terminal::Runs;
use simpleharness_link::visible::written_out;

use super::{Closes, Closing};
use crate::close_question::{Answers, Asked, Choice, CloseQuestion};
use crate::i18n::Words;
use crate::words::{short_path, whole};

const WIDE: f32 = 260.0;
const LONGEST_NAME: usize = 40;

#[derive(Clone)]
pub(super) struct Question {
  pub closing: Closing,
  pub on_press: Arc<dyn Fn(Closes) + Send + Sync>,
}

impl PartialEq for Question {
  fn eq(&self, other: &Self) -> bool {
    self.closing == other.closing && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

pub(super) struct TerminalQuestion(CloseQuestion);

impl Component for TerminalQuestion {
  type Props = Question;

  fn create(ctx: &mut Ctx) -> Self {
    Self(CloseQuestion::create(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Question { closing, on_press } = ctx.props::<Question>().clone();
    let words = Words::of(ctx);
    let many = match &closing.runs {
      Runs::Programs(running) => running.programs,
      Runs::Nothing | Runs::Unknown => 1,
    };
    let says = match &closing.runs {
      Runs::Programs(running) if running.programs > 1 => {
        words.t_count("terminal.close.several", whole(running.programs.into()))
      }
      Runs::Programs(running) if !program(&running.command).is_empty() => {
        let program = written_out(program(&running.command)).into_owned();
        words.t_args("terminal.close.one", [("program", short_path(&program, LONGEST_NAME))])
      }
      _ => words.t("terminal.close.maybe"),
    };
    let choice = |id: &'static str, says: &str, answer: Closes, is_main: bool| Choice {
      id,
      says: words.t(says),
      answer,
      is_main,
    };
    let end = match many {
      1 => "terminal.close.end",
      _ => "terminal.close.end_several",
    };
    let choices = [
      choice(
        "terminal-close-to-background",
        "terminal.close.background",
        Closes::InBackground,
        true,
      ),
      choice("terminal-keep-open", "terminal.close.keep", Closes::Keep, false),
      choice("terminal-close-and-end", end, Closes::AndEnds, false),
    ];
    let asked = Asked {
      id: "terminal-closing",
      says,
      answers: Answers::Below { width: WIDE, choices },
      keeps: Closes::Keep,
      asks_for_focus: closing.asks_for_focus,
      on_press,
    };
    self.0.drawn(ctx, asked)
  }
}

/// The name of a program as one says it, of the command that started it.
fn program(command: &str) -> &str {
  let command = command.trim_start();
  let path = match command.strip_prefix('"') {
    Some(quoted) => quoted.split('"').next(),
    None => command.split_whitespace().next(),
  };
  let name = path.unwrap_or_default().rsplit(['/', '\\']).next().unwrap_or_default();
  let end = name.len().saturating_sub(4);
  match name.is_char_boundary(end) && name[end..].eq_ignore_ascii_case(".exe") {
    true => &name[..end],
    false => name,
  }
}

#[cfg(test)]
mod tests {
  use super::program;

  #[test]
  fn a_program_is_named_without_its_folder_and_its_arguments() {
    assert_eq!(program(r"target\debug\ferry-times.exe harbour.csv"), "ferry-times");
    assert_eq!(program(r#""C:\Program Files\nodejs\node.EXE" server.js"#), "node");
    assert_eq!(program("/usr/bin/python3 -m http.server"), "python3");
    assert_eq!(program("vim"), "vim");
    assert_eq!(program("日本"), "日本");
    assert_eq!(program(""), "");
  }
}
