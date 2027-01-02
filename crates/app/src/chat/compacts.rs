use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use lurq::ui::Button;
use simpleharness_link::chat::Begun;
use simpleharness_link::memory::Memory;
use simpleharness_link::messages::With;
use simpleharness_link::turn::{Failure, FailureKind};
use simpleharness_link::visible::written_out;
use simpleharness_ui::chat::not_compacted;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{Opens, State, step};
use simpleharness_ui::{memory, notice};

use crate::chat::plan::Folding;
use crate::chat::transcript::OnPress;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::{Compacts, CompactsEnd, Key};

#[derive(Clone)]
pub struct CompactsLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub compacts: Compacts,
  pub on_link: OnPress,
}

impl PartialEq for CompactsLineProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.chat, self.key, &self.compacts) == (&other.chat, other.key, &other.compacts)
      && Arc::ptr_eq(&self.on_link, &other.on_link)
  }
}

pub struct CompactsLine {
  desk: Desk,
  folding: Folding,
}

impl Component for CompactsLine {
  type Props = CompactsLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      folding: Folding::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<CompactsLineProps>().clone();
    let words = Words::of(ctx);
    let Compacts {
      by,
      alone,
      since,
      end,
      is_last,
      ..
    } = &props.compacts;
    let id = format!("compacts-{}", props.key);
    let does = words.t(if *alone {
      "compacts.autocompacting"
    } else {
      "compacts.compacting"
    });
    let done = words.t(if *alone {
      "compacts.autocompacted"
    } else {
      "compacts.compacted"
    });
    let agent = [("agent", written_out(&by.agent))];
    let why = match end {
      None => return Element::from(step(id, State::Running { since: *since }, &does)),
      Some(CompactsEnd::LastSeen { at }) => {
        let state = State::LastSeen { since: *since, at: *at };
        return step(id, state, &does).into();
      }
      Some(CompactsEnd::ForItself { after }) => {
        return step(id, State::Done { after: Some(*after) }, &done).into();
      }
      Some(CompactsEnd::Memory { memory, after }) => {
        return self.done(&props, id, &done, memory, *after);
      }
      Some(CompactsEnd::Stopped) => {
        let again = is_last.then(|| self.again(&words, &props));
        return notice::stopped(ctx, &id, &words.t_args("compacts.stopped", agent), again);
      }
      Some(CompactsEnd::Interrupted) => words.t_args("compacts.interrupted", agent),
      Some(CompactsEnd::Failed(failure)) => self.why(&words, by, failure),
    };
    let again = is_last.then(|| self.again(&words, &props));
    not_compacted(ctx, &why, again).id(id)
  }
}

impl CompactsLine {
  fn done(&self, props: &CompactsLineProps, id: String, says: &str, memory: &Arc<Memory>, after: u64) -> Element {
    let is_open = self.folding.is_open(&props.chat, props.key, false);
    let opened = is_open.then(|| memory::Opened {
      id: format!("{id}-memory").into(),
      memory: memory.clone(),
      unfolded: props.chat.own(props.key),
      on_link: props.on_link.clone(),
    });
    let line =
      step(id, State::Done { after: Some(after) }, says).opens(Opens::Below { is_open }, self.folding.on_press());
    match opened {
      Some(opened) => line.below(opened).into(),
      None => line.into(),
    }
  }

  fn why(&self, words: &Words, by: &Begun, failure: &Failure) -> Arc<str> {
    let agent = ("agent", written_out(&by.agent).into_owned());
    let clock = &self.desk.clock;
    match failure.kind {
      FailureKind::SignedOut => words.t_args("compacts.signed_out", [agent]),
      // Of a limit that is only that of one model the runner says which one it is.
      FailureKind::AtLimit { until: Some(until) } if failure.told.key != "agent.model_at_limit" => {
        // Read by the minute only while it can still change what is said.
        if until <= clock.now() {
          return words.t_args("compacts.was_at_limit", [agent]);
        }
        let until = words.until(until, clock.by_the_minute(), &clock.zone());
        words.t_args("compacts.at_limit", [agent, ("until", until.to_string())])
      }
      _ => {
        let why = words.told(&failure.told).to_string();
        words.t_args("compacts.because", [agent, ("why", why)])
      }
    }
  }

  fn again(&self, words: &Words, props: &CompactsLineProps) -> Button {
    let CompactsLineProps {
      chat, key, compacts, ..
    } = props.clone();
    let known = &self.desk.known;
    let has_account = known
      .settings()
      .with(|settings| settings.account(&compacts.by.account).is_some());
    let id = format!("compact-again-{key}");
    let again = move || {
      let Begun {
        account, model, effort, ..
      } = compacts.by.clone();
      chat.compact(&compacts.keep, With { account, model, effort });
    };
    quiet(&words.t("common.try_again"))
      .id(&*id)
      .disabled(!has_account || known.is_away())
      .on_click(self.desk.keys.presses().once(&id, again))
  }
}
