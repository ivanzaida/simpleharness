mod again;
mod mended;

use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use lurq::ui::Button;
use simpleharness_link::chat::Begun;
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{quiet, tip, working};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice;

use crate::chat::end::again::{IsTried, met, next, other, tries};
use crate::chat::end::mended::is_mended;
use crate::desk::Desk;
use crate::known::{Mend, OpenChat, SignInTo};
use crate::place::Dialog;
use crate::story::{End, Key};

/// The answer about a key can be here before the news of it, and nobody says whether a question was only closed.
const UNTIL_TOLD: Duration = Duration::from_secs(1);

#[derive(Clone, PartialEq)]
pub struct EndLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub end: End,
}

pub struct EndLine {
  desk: Desk,
  mended_by: Ref<MendedBy>,
  asks_for_key_of: Ref<Option<String>>,
  mend: ElementRef,
  cancel: ElementRef,
  again: ElementRef,
}

#[derive(Clone, Copy, PartialEq)]
enum MendedBy {
  Nothing,
  Help(Mend),
  Browser,
}

impl Component for EndLine {
  type Props = EndLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (mended_by, asks_for_key_of) = (Ref::new(MendedBy::Nothing), Ref::new(None));
    let forgets = {
      let (desk, asks) = (desk.clone(), asks_for_key_of.clone());
      ctx.create_timeout(UNTIL_TOLD, move || forget_if_closed(&desk, &asks))
    };
    ctx.on_effect({
      let (desk, mended_by, asks) = (desk.clone(), mended_by.clone(), asks_for_key_of.clone());
      let dialogs = desk.dialogs.all().clone();
      move || {
        dialogs.with(|_| ());
        if !leads_on_after_a_key(&desk, &asks, mended_by.get()) && has_closed(&desk, &asks) {
          forgets.restart();
        }
      }
    });
    Self {
      desk,
      mended_by,
      asks_for_key_of,
      mend: ElementRef::new(),
      cancel: ElementRef::new(),
      again: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<EndLineProps>().clone();
    let EndLineProps { key, end, .. } = &props;
    let by = &end.by;
    let mended_by = if end.is_last {
      self.mended_by(&props)
    } else {
      MendedBy::Nothing
    };
    self.keeps_the_focus(ctx, end.is_last, mended_by);
    let words = Words::of(ctx);
    let mut helps = Vec::new();
    if end.is_last {
      helps.extend(self.mends(&words, by, *key, mended_by));
      helps.push(self.tries_again(&words, &props));
    }
    let why = match &end.how {
      Ended::Done => unreachable!("a turn that is done has no line for its end"),
      Ended::Stopped => {
        let what = words.t_args("ends.stopped", [("agent", written_out(&by.agent))]);
        return notice::stopped(ctx, &what, helps).id(format!("end-{key}"));
      }
      Ended::Interrupted => words.t("ends.interrupted"),
      Ended::Failed(failure) => self.why(&words, end, failure),
    };
    let refused = match mended_by {
      MendedBy::Help(Mend::SignIn) => self.desk.known.sign_in_of(&signs_in(by)),
      _ => None,
    };
    let why = match refused.and_then(|signing_in| signing_in.refused) {
      Some(refusal) => format!("{why} {}", words.told(&refusal.told)).into(),
      None => why,
    };
    notice::failed(ctx, &why, helps).id(format!("end-{key}"))
  }
}

impl EndLine {
  fn why(&self, words: &Words, end: &End, failure: &Failure) -> Arc<str> {
    let is_of_account = matches!(
      failure.kind,
      FailureKind::SignedOut | FailureKind::KeyRefused | FailureKind::AtLimit { .. }
    );
    if is_of_account && !self.has_account(end) {
      return words.t_args("ends.account_removed", [("agent", written_out(&end.by.agent))]);
    }
    if let Some(says) = self.of_which_account(words, end, failure) {
      return says;
    }
    let says = match failure.kind {
      FailureKind::SignedOut => Some(words.t_args("ends.signed_out", [("agent", &end.by.agent)])),
      FailureKind::AtLimit { until: Some(until) } => self.at_limit(words, end, until),
      _ => None,
    };
    says.unwrap_or_else(|| words.told(&failure.told))
  }

  fn has_account(&self, end: &End) -> bool {
    let settings = self.desk.known.settings();
    settings.with(|settings| settings.account(&end.by.account).is_some())
  }

  fn of_which_account(&self, words: &Words, end: &End, failure: &Failure) -> Option<Arc<str>> {
    let (known, by) = (&self.desk.known, &end.by);
    let mut model = None;
    let says = match failure.kind {
      FailureKind::SignedOut => "ends.account_signed_out",
      // Of a key that the runner no longer finds it says the account itself.
      FailureKind::KeyRefused if failure.told.key == "agent.key_refused" => {
        match known.mend(&by.account, &failure.kind)? {
          Mend::AddKey => "ends.account_has_no_key",
          _ => "ends.account_key_refused",
        }
      }
      FailureKind::AtLimit { until: None } => match &*failure.told.key {
        "agent.out_of_money" => "ends.account_out_of_money",
        "agent.at_limit" => "ends.account_at_limit",
        "agent.model_at_limit" => {
          model = Some(met(known, end)?);
          "ends.account_at_limit_of_model"
        }
        _ => return None,
      },
      _ => return None,
    };
    let account = known.name_beside_others(&by.account)?;
    let by = [("agent", &by.agent), ("account", &account)];
    Some(match &model {
      Some(model) => words.t_args(says, by.into_iter().chain([("model", model)])),
      None => words.t_args(says, by),
    })
  }

  fn at_limit(&self, words: &Words, end: &End, until: u64) -> Option<Arc<str>> {
    let (known, clock, by) = (&self.desk.known, &self.desk.clock, &end.by);
    let name = known
      .settings()
      .with(|settings| Some(settings.account(&by.account)?.name.clone()))?;
    let (agent, account) = (("agent", by.agent.as_str()), ("account", name.as_str()));
    // Read by the minute only while it can still change what is said.
    if until <= clock.now() {
      return Some(words.t_args("ends.was_at_limit", [agent, account]));
    }
    let now = clock.by_the_minute();
    let until = words.until(until, now, &clock.zone());
    let until = ("until", &*until);
    Some(match met(known, end) {
      Some(model) => words.t_args("ends.model_at_limit", [agent, account, ("model", &model), until]),
      None => words.t_args("ends.at_limit", [agent, account, until]),
    })
  }

  fn mended_by(&self, props: &EndLineProps) -> MendedBy {
    let EndLineProps { chat, key, end } = props;
    let (known, by) = (&self.desk.known, &end.by);
    let Ended::Failed(failure) = &end.how else {
      return MendedBy::Nothing;
    };
    let mend = known.mend(&by.account, &failure.kind);
    let Some(mend) = mend.filter(|_| self.has_account(end)) else {
      return MendedBy::Nothing;
    };
    // Asked first, for a line can come into sight while the browser is waited for.
    let is_mended = is_mended(known, chat, *key, &by.account, mend);
    let waits = mend == Mend::SignIn
      && known
        .sign_in_of(&signs_in(by))
        .is_some_and(|signing_in| signing_in.refused.is_none());
    match (waits, is_mended) {
      (true, _) => MendedBy::Browser,
      (false, true) => MendedBy::Nothing,
      (false, false) => MendedBy::Help(mend),
    }
  }

  fn mends(&self, words: &Words, by: &Begun, key: Key, mended_by: MendedBy) -> Vec<Button> {
    let is_away = self.desk.known.is_away();
    let (desk, presses) = (self.desk.clone(), self.desk.keys.presses());
    match mended_by {
      MendedBy::Nothing => Vec::new(),
      MendedBy::Help(mend) => {
        let (account, control) = (by.account.clone(), format!("{}-{key}", id(mend)));
        let asks = self.asks_for_key_of.clone();
        let helps = move || {
          asks.set(matches!(mend, Mend::ReplaceKey | Mend::AddKey).then(|| account.clone()));
          desk.help(&account, mend);
        };
        let help = quiet(&mend.label(words))
          .id(&*control)
          .ref_element(self.mend.clone())
          .disabled(is_away && mend != Mend::Install)
          .on_click(presses.once(&control, helps));
        vec![help]
      }
      MendedBy::Browser => {
        let (to, control) = (signs_in(by), format!("cancel-sign-in-{key}"));
        let waits = working(quiet(&words.t("common.waiting_for_browser")))
          .id(format!("waiting-for-browser-{key}"))
          .ref_element(self.mend.clone());
        let cancel = quiet(&words.t("common.cancel"))
          .id(&*control)
          .ref_element(self.cancel.clone())
          .disabled(is_away)
          .on_click(presses.once(&control, move || desk.known.cancel(&to)));
        vec![waits, cancel]
      }
    }
  }

  fn tries_again(&self, words: &Words, props: &EndLineProps) -> Button {
    let EndLineProps { chat, key, end } = props.clone();
    let known = self.desk.known.clone();
    let with = next(&known, &chat, &end);
    let other = with.as_ref().and_then(|with| other(&known, with, &end.by));
    let says = match other {
      Some(other) => words.t_args("ends.try_again_with", [("other", other)]),
      None => words.t("common.try_again"),
    };
    let control = format!("try-again-{key}");
    let button = quiet(&says)
      .id(&*control)
      .ref_element(self.again.clone())
      .tooltip_when_cut(true)
      .loading(chat.own::<IsTried>(key).with(|IsTried(is_tried)| *is_tried))
      .disabled(with.is_none() || known.is_away());
    match with {
      Some(with) => {
        let again = move || tries(&known, &chat, key, &with);
        button.on_click(self.desk.keys.presses().once(&control, again))
      }
      None if known.has_no_account() => button.tooltip(tip(&words.t("common.add_account_first"))),
      None => button,
    }
  }

  /// lurq drops the focus together with the button that had it.
  fn keeps_the_focus(&self, ctx: &Ctx, is_last: bool, mended_by: MendedBy) {
    let has_focus = |button: &ElementRef| button.focus_signal().get_untracked();
    let was_mending = has_focus(&self.mend) || has_focus(&self.cancel);
    let has_changed = self.mended_by.get() != mended_by;
    self.mended_by.set(mended_by);
    if !is_last {
      forget_if_closed(&self.desk, &self.asks_for_key_of);
      if was_mending || has_focus(&self.again) {
        self.desk.places.to_message_box();
      }
    } else if !leads_on_after_a_key(&self.desk, &self.asks_for_key_of, mended_by) && was_mending && has_changed {
      ctx.focus(match mended_by {
        MendedBy::Nothing => &self.again,
        MendedBy::Help(_) | MendedBy::Browser => &self.mend,
      });
    }
  }
}

/// Whether the account has its key is heard before its question closes, or after.
fn leads_on_after_a_key(desk: &Desk, asks_for_key_of: &Ref<Option<String>>, mended_by: MendedBy) -> bool {
  let leads_on = mended_by == MendedBy::Nothing && has_closed(desk, asks_for_key_of);
  if leads_on {
    asks_for_key_of.set(None);
    desk.places.to_message_box();
  }
  leads_on
}

fn forget_if_closed(desk: &Desk, asks_for_key_of: &Ref<Option<String>>) {
  if has_closed(desk, asks_for_key_of) {
    asks_for_key_of.set(None);
  }
}

fn has_closed(desk: &Desk, asks_for_key_of: &Ref<Option<String>>) -> bool {
  asks_for_key_of.get().is_some_and(|account| {
    let asks = Dialog::Key { account };
    let all = desk.dialogs.all();
    !all.with_untracked(|all| all.iter().any(|opened| *opened.dialog() == asks))
  })
}

fn signs_in(by: &Begun) -> SignInTo {
  SignInTo::Account(by.account.clone())
}

fn id(mend: Mend) -> &'static str {
  match mend {
    Mend::SignIn => "sign-in",
    Mend::ReplaceKey => "replace-key",
    Mend::AddKey => "add-key",
    Mend::Install => "how-to-install",
  }
}
