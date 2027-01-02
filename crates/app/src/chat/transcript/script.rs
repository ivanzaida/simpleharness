use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Text};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::scripts::{Fault, FaultKind, Script, ScriptEnded};
use simpleharness_link::visible::written_out;
use simpleharness_ui::chat::file_link;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::picture::Whose;
use simpleharness_ui::reply::{Pressed, Reply};
use simpleharness_ui::step::{Opens, State, Word, step};
use simpleharness_ui::theme::{Shade, Space, Type};

use super::{ALL, OnPress};
use crate::chat::asking::script_name;
use crate::chat::picture::small;
use crate::chat::step::{StepLine, StepLineProps};
use crate::desk::Desk;
use crate::known::connection::last_seen;
use crate::known::{Fold, Known, OpenChat};
use crate::story::{Key, Says, Showed};

pub struct ScriptLine {
  known: Known,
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
      known: Desk::of(ctx).known.clone(),
      fold,
      toggle: Arc::new(move || {
        toggle.update(|fold| {
          *fold = match *fold {
            Fold::Open => Fold::Folded,
            Fold::Folded | Fold::AsItBegins => Fold::Open,
          }
        })
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let StepLineProps { chat, line, .. } = ctx.props::<StepLineProps>().clone();
    let words = Words::of(ctx);
    let Says::Script(run) = &line.says else {
      return Column::new();
    };
    let id = format!("script-{}", run.script.run);
    let after = run
      .end
      .as_ref()
      .and_then(|(end, _)| run.began.map(|start| end.saturating_sub(start)));
    let done = State::Done { after };
    let failed = State::Failed { after };
    let (state, verb, result) = match run.end.as_ref().map(|(_, end)| end) {
      None => match run.began {
        Some(since) => match last_seen(&self.known) {
          Some(at) => (State::LastSeen { since, at }, "scripts.running", None),
          None => (State::Running { since }, "scripts.running", None),
        },
        None => (done, "scripts.run", None),
      },
      Some(ScriptEnded::Done) => (done, "scripts.ran", None),
      Some(ScriptEnded::Stopped) if run.began.is_none() => {
        (State::Stopped { after }, "scripts.run", Some("scripts.not_started"))
      }
      Some(ScriptEnded::Interrupted) if run.began.is_none() => (failed, "scripts.run", Some("scripts.interrupted")),
      Some(ScriptEnded::Stopped) => (State::Stopped { after }, "scripts.ran", Some("scripts.stopped")),
      Some(ScriptEnded::Interrupted) => (failed, "scripts.ran", Some("scripts.interrupted")),
      Some(ScriptEnded::Denied) => (done, "scripts.run", Some("scripts.denied")),
      Some(ScriptEnded::Unusable(_)) => (failed, "scripts.run", Some("scripts.failed")),
      Some(ScriptEnded::Failed(fault)) => match fault.kind {
        FaultKind::Denied => (failed, "scripts.ran", Some("scripts.denied")),
        _ => (failed, "scripts.ran", Some("scripts.failed")),
      },
    };
    let is_open = self.fold.get() == Fold::Open;
    let mut row = step(id.as_str(), state, &words.t(verb))
      .about([Word::Plain(format!("/{}", run.script.name))])
      .result(result.map(|result| words.t(result).to_string()))
      .opens(Opens::Below { is_open }, self.toggle.clone());
    if is_open {
      let mut below = Column::new()
        .padding_left(Space::Md)
        .width(ALL)
        .spacing(Space::Xs)
        .child(body(&script_name(&words, &chat, &run.script)).color(Shade::Soft));
      for step in run.steps.iter() {
        if let Says::Step(_) = step.says {
          let props = StepLineProps {
            nested: false,
            is_said_above: false,
            chat: chat.clone(),
            helper: None,
            line: step.clone(),
          };
          below = below.child(ctx.mount_keyed::<StepLine>(&step.key.to_string(), props));
        }
      }
      if let Some((_, ScriptEnded::Failed(fault))) = &run.end {
        below = below.with_children(place(&words, fault).map(|place| body(&place).color(Shade::Soft)));
      }
      row = row.below(below);
    }
    Column::new().width(ALL).overflow_visible().child(Element::from(row))
  }
}

fn body(text: &str) -> Text {
  Text::new(&written_out(text)).variant(Type::Label.wrapped())
}

fn place(words: &Words, fault: &Fault) -> Option<Arc<str>> {
  let file = written_out(fault.file.as_deref()?);
  Some(match fault.line {
    Some(line) => words.t_args(
      "scripts.place",
      [("file", &*file), ("line", &*words.number(line as usize))],
    ),
    None => file.into(),
  })
}

#[derive(Clone)]
pub struct FromScriptProps {
  pub chat: OpenChat,
  pub key: Key,
  pub script: Script,
  pub showed: Showed,
  pub is_named: bool,
  pub on_press: OnPress,
}

impl PartialEq for FromScriptProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.chat, self.key, &self.script, self.is_named) == (&other.chat, other.key, &other.script, other.is_named)
      && self.showed == other.showed
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

pub struct FromScript;

impl Component for FromScript {
  type Props = FromScriptProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let FromScriptProps {
      chat,
      key,
      script,
      showed,
      is_named,
      on_press,
    } = ctx.props::<FromScriptProps>().clone();
    let (words, id) = (Words::of(ctx), format!("script-{key}"));
    let label = is_named.then(|| {
      let name = script_name(&words, &chat, &script);
      let label = match &showed {
        Showed::Sent(_) => words.t_args("scripts.sent", [("name", name)]),
        Showed::Notice { .. } => words.t_args("scripts.notice", [("name", name)]),
        _ => name,
      };
      body(&label).color(Shade::Soft)
    });
    let shown: Element = match showed {
      Showed::Text(text) | Showed::Sent(text) => body(&text).into(),
      Showed::Notice { title, text } => Column::new()
        .width(ALL)
        .spacing(Space::Xxs)
        .child(body(&title))
        .child(body(&text))
        .into(),
      Showed::File(path) => {
        let opens = path.clone();
        let on_open = Arc::new(move || on_press(Pressed::File(opens.clone())));
        file_link(ctx, &format!("{id}-file"), &path, on_open)
      }
      Showed::Markdown(text) => Reply {
        id: format!("{id}-reply").into(),
        text,
        grows: false,
        on_press,
      }
      .into(),
      Showed::Reason(why) => Element::from(body(&words.told(&why))).id(format!("script-{}-reason", script.run)),
      Showed::Pictures(pictures) => small(&chat, &id, &pictures, Whose::Tool),
    };
    Column::new()
      .width(ALL)
      .overflow_visible()
      .id(id)
      .spacing(Space::Xxs)
      .with_children(label)
      .child(shown)
  }
}
