use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Text};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::scripts::{Fault, FaultKind, NotNamed, ScriptEnded};
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{Opens, State, Word, step};
use simpleharness_ui::theme::{Shade, Space, Type};

use super::ALL;
use crate::chat::asking::script_name;
use crate::chat::step::{StepLine, StepLineProps};
use crate::known::Fold;
use crate::story::Says;

pub struct ScriptLine {
  fold: Signal<Fold>,
  toggle: Arc<dyn Fn() + Send + Sync>,
}

impl Component for ScriptLine {
  type Props = StepLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let props = ctx.props::<StepLineProps>();
    let fold = props.chat.fold(props.line.key);
    let toggle = fold.clone();
    Self {
      fold,
      toggle: Arc::new(move || {
        toggle.update(|f| {
          *f = if matches!(f, Fold::Folded) {
            Fold::Open
          } else {
            Fold::Folded
          }
        })
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let StepLineProps { chat, line, .. } = ctx.props::<StepLineProps>().clone();
    let words = Words::of(ctx);
    let id = format!("script-{}", line.key);
    let body = |text: &str| Text::new(&written_out(text)).variant(Type::Label.wrapped());
    if let Says::FromScript {
      script,
      text,
      title,
      sent,
    } = &line.says
    {
      let name = script_name(&words, &chat, script);
      let label = if *sent {
        words.t_args("scripts.sent", [("name", name)])
      } else if title.is_some() {
        words.t_args("scripts.notice", [("name", name)])
      } else {
        name
      };
      return Element::from(
        Column::new()
          .width(ALL)
          .id(id)
          .spacing(Space::Xxs)
          .child(body(&label).color(Shade::Soft))
          .with_children(title.as_deref().map(body))
          .child(body(text)),
      );
    }
    let Says::Script(run) = &line.says else {
      return Column::new().into();
    };
    let after = run
      .end
      .as_ref()
      .and_then(|(end, _)| run.began.map(|start| end.saturating_sub(start)));
    let done = State::Done { after };
    let failed = State::Failed { after };
    let (state, verb, result) = match run.end.as_ref().map(|(_, end)| end) {
      None => match run.began {
        Some(since) => (State::Running { since }, "scripts.running", None),
        None => (done, "scripts.run", None),
      },
      Some(ScriptEnded::Done) => (done, "scripts.ran", None),
      Some(ScriptEnded::Stopped) => (
        State::Stopped { after },
        "scripts.ran",
        Some(words.t("scripts.stopped")),
      ),
      Some(ScriptEnded::Interrupted) => (failed, "scripts.ran", Some(words.t("scripts.interrupted"))),
      Some(ScriptEnded::Denied) => (done, "scripts.run", Some(words.t("scripts.denied"))),
      Some(ScriptEnded::Unusable(why)) => (failed, "scripts.run", Some(words.told(why))),
      Some(ScriptEnded::Failed(fault)) => (failed, "scripts.ran", Some(problem(&words, fault))),
    };
    let is_open = !matches!(self.fold.get(), Fold::Folded);
    let mut row = step(id, state, &words.t(verb))
      .about([Word::Plain(format!("/{}", run.script.name))])
      .result(result.map(|s| s.to_string()))
      .opens(Opens::Below { is_open }, self.toggle.clone());
    if is_open {
      let mut below = Column::new()
        .padding_left(Space::Md)
        .width(ALL)
        .spacing(Space::Xs)
        .child(body(&script_name(&words, &chat, &run.script)).color(Shade::Soft))
        .child(body(&run.text));
      for step in run.steps.iter() {
        if let Says::Step(_) = step.says {
          let props = StepLineProps {
            nested: false,
            chat: chat.clone(),
            helper: None,
            line: step.clone(),
          };
          below = below.child(ctx.mount_keyed::<StepLine>(&step.key.to_string(), props));
        }
      }
      if let Some((_, ScriptEnded::Failed(fault))) = &run.end {
        below = below
          .with_children(fault.file.as_deref().map(body))
          .child(body(&fault.words));
      }
      row = row.below(below);
    }
    Element::from(row)
  }
}

fn problem(words: &Words, fault: &Fault) -> Arc<str> {
  match &fault.kind {
    FaultKind::NotNamed(missing) => match missing {
      NotNamed::Run(command) => words.t_args("scripts.unnamed", [("command", written_out(command))]),
      NotNamed::Read(path) => words.t_args("scripts.read_missing", [("path", written_out(path))]),
      NotNamed::Change(path) => words.t_args("scripts.change_missing", [("path", written_out(path))]),
      NotNamed::TellAgent => words.t("scripts.tell_missing"),
      NotNamed::ReadChat => words.t("scripts.chat_missing"),
      NotNamed::OpenChats => words.t("scripts.open_missing"),
      NotNamed::UseSecret(name) => words.t_args("scripts.secret_missing", [("name", written_out(name))]),
    },
    FaultKind::Denied => words.t("scripts.denied"),
    _ => match fault.line {
      Some(n) => words.t_args("scripts.line", [("line", words.number(n as usize))]),
      None => words.t("scripts.failed"),
    },
  }
}
