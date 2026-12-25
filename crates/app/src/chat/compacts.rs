use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use lurq::ui::Button;
use simpleharness_link::chat::{Begun, Compacted};
use simpleharness_link::messages::With;
use simpleharness_link::turn::{Failure, FailureKind};
use simpleharness_link::visible::written_out;
use simpleharness_ui::chat::{not_summed_up, summed_up_all, sums_up_all};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::{Compacts, Key};

#[derive(Clone, PartialEq)]
pub struct CompactsLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub compacts: Compacts,
}

pub struct CompactsLine {
  desk: Desk,
}

impl Component for CompactsLine {
  type Props = CompactsLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<CompactsLineProps>().clone();
    let (words, key) = (Words::of(ctx), props.key);
    let Compacts {
      by, became, is_last, ..
    } = &props.compacts;
    let agent = [("agent", written_out(&by.agent))];
    let line = match became {
      None => sums_up_all(&words, &by.agent),
      Some(Compacted::Done { .. }) => summed_up_all(&words, &by.agent),
      Some(Compacted::Stopped) => {
        let again = is_last.then(|| self.again(&words, &props));
        notice::stopped(ctx, &words.t_args("compacts.stopped", agent), again)
      }
      Some(Compacted::Interrupted) => {
        let again = is_last.then(|| self.again(&words, &props));
        not_summed_up(ctx, &words.t_args("compacts.interrupted", agent), again)
      }
      Some(Compacted::Failed(failure)) => {
        let again = is_last.then(|| self.again(&words, &props));
        not_summed_up(ctx, &self.why(&words, by, failure), again)
      }
    };
    line.id(format!("compacts-{key}"))
  }
}

impl CompactsLine {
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

  /// With whoever has tried it, for only that one can have room from it.
  fn again(&self, words: &Words, props: &CompactsLineProps) -> Button {
    let CompactsLineProps { chat, key, compacts } = props.clone();
    let known = &self.desk.known;
    let has_account = known
      .settings()
      .with(|settings| settings.account(&compacts.by.account).is_some());
    let id = format!("sum-up-again-{key}");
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
