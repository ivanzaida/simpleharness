use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::mail::{FileNow, Mail, Party};
use simpleharness_link::messages::{Refusal, With};
use simpleharness_link::turn::{Failure, FailureKind, ToolAnswer};
use simpleharness_link::woken::Held;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::unfolds;
use simpleharness_ui::output::in_place_of_output;
use simpleharness_ui::signals::set;
use simpleharness_ui::step::Opens;
use simpleharness_ui::theme::Space;
use simpleharness_ui::woken::{self as drawn, Press, Subject, Tells, Why};

use super::end::again::{free_of_its_agent, is_used_up, model_in};
use super::end::mended::is_mended;
use super::step::output::AnsweredProps;
use super::title::TitleNow;
use super::transcript::reading::Reading;
use super::waiting::agent_of;
use crate::desk::Desk;
use crate::known::{Known, OpenChat};
use crate::place::{Pane, Place};
use crate::story::words::together;
use crate::story::{Happened, HelperEnded, Key, OfHelper, OfTask, Untold, Woken, WokenBy};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
pub struct WokenLinesProps {
  pub chat: OpenChat,
  pub key: Key,
  pub woken: Woken,
}

pub struct WokenLines;

impl Component for WokenLines {
  type Props = WokenLinesProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let WokenLinesProps { chat, key, woken } = ctx.props::<WokenLinesProps>().clone();
    let last = woken.by.len().saturating_sub(1);
    let lines = woken.by.iter().enumerate().map(|(at, of)| {
      let props = OneProps {
        chat: chat.clone(),
        key,
        at,
        of: of.clone(),
        untold: woken.untold.clone().filter(|_| at == last),
      };
      // The same one can stand there twice.
      let of = match of {
        WokenBy::Task(of) => format!("{}-{}-{at}", of.task, of.begun),
        WokenBy::Helper(of) => format!("helper-{}-{}-{at}", of.helper, of.begun),
        WokenBy::Mail(of) => format!("mail-{}-{at}", of.at),
        WokenBy::File(of) => format!("file-{}-{at}", of.at),
      };
      ctx.mount_keyed::<One>(&of, props)
    });
    let lines: Vec<Element> = lines.collect();
    Column::new()
      .width(ALL)
      .overflow_visible()
      .spacing(Space::Sm)
      .with_children(lines)
  }
}

#[derive(Clone, PartialEq)]
struct OneProps {
  chat: OpenChat,
  key: Key,
  at: usize,
  of: WokenBy,
  untold: Option<Untold>,
}

#[derive(Clone, Default)]
struct OpenWithoutPane(BTreeSet<(usize, u32, u64)>);

#[derive(Clone, Copy, Default, PartialEq)]
struct IsBeingTold(bool);

type Now = Arc<Mutex<Option<(u64, Option<With>)>>>;

struct One {
  desk: Desk,
  title: TitleNow,
  has_pane: Memo<bool>,
  is_in_pane: Memo<bool>,
  is_open: Memo<bool>,
  is_being_told: Signal<IsBeingTold>,
  tells: Now,
  button: ElementRef,
  element: ElementRef,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for One {
  type Props = OneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let OneProps { chat, key, at, of, .. } = ctx.props::<OneProps>().clone();
    let goes_to = match &of {
      WokenBy::Mail(mail) => mail.from.chat(),
      WokenBy::Task(_) | WokenBy::Helper(_) | WokenBy::File(_) => None,
    };
    let (task, begun, has_pane, pane) = match &of {
      WokenBy::Task(OfTask { task, begun, .. }) => {
        let (task, begun, tasks) = (*task, *begun, chat.tasks.clone());
        let is_there = move || tasks.with(|tasks| tasks.iter().any(|own| (own.id, own.begun) == (task, begun)));
        (task, begun, ctx.memo(is_there), Pane::Tasks { task: Some(task) })
      }
      WokenBy::Helper(OfHelper { helper, begun, .. }) => {
        let (helper, helpers) = (*helper, chat.helpers.clone());
        let is_there = move || helpers.with(|helpers| helpers.iter().any(|own| own.number == helper));
        let pane = Pane::Helpers { helper: Some(helper) };
        (helper, *begun, ctx.memo(is_there), pane)
      }
      WokenBy::Mail(mail) => {
        let (known, helpers, from) = (desk.known.clone(), chat.helpers.clone(), mail.from.clone());
        let is_there = move || match &from {
          Party::Chat { chat, .. } => known.title_of(*chat).is_some(),
          Party::Helper { helper, .. } => helpers.with(|helpers| helpers.iter().any(|own| own.number == *helper)),
          Party::Agent(_) => false,
        };
        let helper = mail.from.helper();
        (0, 0, ctx.memo(is_there), Pane::Helpers { helper })
      }
      WokenBy::File(_) => (0, 0, ctx.memo(|| false), Pane::Helpers { helper: None }),
    };
    let is_in_pane = {
      let (side, pane) = (desk.side.clone(), pane.clone());
      ctx.memo(move || side.shows(&pane))
    };
    let (open, own) = (chat.own::<OpenWithoutPane>(key), (at, task, begun));
    let is_open = {
      let open = open.clone();
      ctx.memo(move || open.with(|OpenWithoutPane(open)| open.contains(&own)))
    };
    let is_being_told = chat.own::<IsBeingTold>(key);
    let (tells, element) = (Now::default(), ElementRef::new());
    let on_press = {
      let (desk, element, reading) = (desk.clone(), element.clone(), ctx.use_context::<Reading>());
      let (has_pane, is_being_told, tells) = (has_pane.clone(), is_being_told.clone(), tells.clone());
      Arc::new(move |press| match press {
        Press::Opens if has_pane.get() => match goes_to {
          Some(chat) => desk.places.go(Place::Chat(chat)),
          None => desk.side.open(pane.clone()),
        },
        Press::Opens => {
          if let Some(reading) = &reading {
            reading.opens(&element);
          }
          open.update(|OpenWithoutPane(open)| {
            if !open.remove(&own) {
              open.insert(own);
            }
          });
        }
        Press::Tells => {
          let now = tells.lock().unwrap_or_else(PoisonError::into_inner).clone();
          let Some((untold, with)) = now.filter(|_| is_being_told.get_untracked() == IsBeingTold(false)) else {
            return;
          };
          is_being_told.set(IsBeingTold(true));
          let is_being_told = is_being_told.clone();
          chat.tell_now(untold, with, move || set(&is_being_told, IsBeingTold(false)));
        }
      })
    };
    Self {
      desk,
      title: TitleNow::default(),
      has_pane,
      is_in_pane,
      is_open,
      is_being_told,
      tells,
      button: ElementRef::new(),
      element,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OneProps {
      chat,
      key,
      at,
      of,
      untold,
    } = ctx.props::<OneProps>().clone();
    let words = Words::of(ctx);
    let id = format!("woken-{key}-{at}");
    let opens = match (self.has_pane.get(), &of) {
      (true, _) => Opens::Pane {
        is_open: self.is_in_pane.get(),
      },
      (false, WokenBy::Task(_)) => Opens::Below {
        is_open: self.is_open.get(),
      },
      (false, WokenBy::Helper(_) | WokenBy::Mail(_) | WokenBy::File(_)) => Opens::Nothing,
    };
    let untold = untold.map(|untold| self.untold(&words, &chat, key, &untold));
    if untold.is_none() {
      self.gives_the_focus_on();
    }
    let of = match of {
      WokenBy::Task(of) => of,
      WokenBy::Helper(_) | WokenBy::Mail(_) | WokenBy::File(_) => {
        let (of, happened) = match of {
          WokenBy::Mail(mail) => (
            self.sender(&words, &chat, &mail),
            drawn::Happened::Wrote(mail.text.into()),
          ),
          WokenBy::File(of) => {
            let happened = match of.now {
              FileNow::Free => drawn::Happened::IsFree,
              FileNow::Released => drawn::Happened::Released,
            };
            (Subject::File(of.file.into()), happened)
          }
          WokenBy::Helper(of) => {
            let happened = self.became(&words, &of);
            let (name, agent) = (of.name, of.agent);
            (Subject::Helper { name, agent }, happened)
          }
          WokenBy::Task(_) => unreachable!("it is drawn below"),
        };
        let line = drawn::Woken {
          id: id.into(),
          happened,
          of,
          opens,
          untold,
          on_press: self.on_press.clone(),
        };
        return Column::new()
          .width(ALL)
          .overflow_visible()
          .ref_element(self.element.clone())
          .child(Element::from(line));
      }
    };
    let happened = match &of.happened {
      Happened::Ended {
        result,
        has_failed,
        after,
      } => drawn::Happened::Ended {
        result: together(result, &words),
        has_failed: *has_failed,
        after: *after,
      },
      Happened::Printed { line, more } => drawn::Happened::Printed {
        line: line.clone(),
        more: *more,
      },
    };
    let below = (opens == Opens::Below { is_open: true }).then(|| {
      let output = format!("{id}-output");
      if of.printed.trim().is_empty() {
        return in_place_of_output(&output, &words.t("transcript.no_longer_runs"));
      }
      let answered = AnsweredProps {
        id: output.into(),
        label: words.t_args("transcript.printed", [("command", &of.command)]),
        answer: Some(Arc::new(ToolAnswer::ok(&*of.printed))),
      };
      answered.mount(ctx)
    });
    let line = drawn::Woken {
      id: id.into(),
      of: Subject::Command(of.command),
      happened,
      opens,
      untold,
      on_press: self.on_press.clone(),
    };
    Column::new()
      .width(ALL)
      .overflow_visible()
      .ref_element(self.element.clone())
      .child(Element::from(line))
      .child(unfolds("below", below).above(Space::Sm.px()))
  }

  fn on_unmounted(&self) {
    self.gives_the_focus_on();
  }
}

impl One {
  fn sender(&self, words: &Words, chat: &OpenChat, mail: &Mail) -> Subject {
    match &mail.from {
      Party::Chat { chat, title } => {
        let now = self.title.get(&self.desk.known, *chat).unwrap_or_else(|| title.clone());
        Subject::Chat(match now.is_empty() {
          true => words.t("words.new_chat"),
          false => now.into(),
        })
      }
      Party::Helper { helper, name } => Subject::Helper {
        name: name.as_str().into(),
        agent: agent_of(chat, *helper).unwrap_or_default().into(),
      },
      Party::Agent(agent) => Subject::Helper {
        name: agent.as_str().into(),
        agent: agent.as_str().into(),
      },
    }
  }

  fn became(&self, words: &Words, of: &OfHelper) -> drawn::Happened {
    let how = match &of.how {
      HelperEnded::Done { after } => drawn::Became::Done { after: *after },
      HelperEnded::StoppedByYou => drawn::Became::StoppedByYou,
      HelperEnded::StoppedWithTheTurn => drawn::Became::StoppedWithTheTurn,
      HelperEnded::CutOff => drawn::Became::CutOff,
      HelperEnded::Failed(failure) => drawn::Became::Stopped {
        why: why_stopped(words, &self.desk.clock, &of.agent, failure),
      },
    };
    drawn::Happened::HelperEnded {
      how,
      commits: of.commits,
      not_committed: of.not_committed,
    }
  }

  /// Once the agent has been told the button is gone, and lurq drops the focus with it.
  fn gives_the_focus_on(&self) {
    if self.button.focus_signal().get_untracked() {
      self.desk.places.to_message_box();
    }
  }

  fn untold(&self, words: &Words, chat: &OpenChat, key: Key, untold: &Untold) -> drawn::Untold {
    let own = With {
      account: untold.by.account.clone(),
      model: untold.by.model.clone(),
      effort: untold.by.effort.clone(),
    };
    let known = &self.desk.known;
    let (why, other) = match &untold.held {
      Held::UntilAWord => (
        Why::NotTold {
          why: None,
          other_account: None,
        },
        None,
      ),
      Held::Refused(refusal) => {
        let needs_another = needs_another_account(known, chat, key, &own, &refusal.kind);
        let other = needs_another.then(|| free_of_its_agent(known, &own, &untold.by.agent));
        let (other, settings) = (other.flatten(), known.settings().get());
        let name = other.as_ref().and_then(|other| settings.account(&other.account));
        let why = Why::NotTold {
          why: Some(self.why(words, untold, refusal)),
          other_account: name.map(|account| account.name.as_str().into()),
        };
        (why, other)
      }
      Held::Enough(times) => {
        let times = usize::try_from(*times).unwrap_or(usize::MAX);
        (Why::WentOnAlone { times }, None)
      }
    };
    *self.tells.lock().unwrap_or_else(PoisonError::into_inner) = Some((untold.number, other));
    drawn::Untold {
      agent: untold.by.agent.clone(),
      why,
      tells: match self.is_being_told.get() {
        IsBeingTold(true) => Tells::Already,
        _ if known.is_away() => Tells::NotNow,
        _ => Tells::AtAPress,
      },
      button: self.button.clone(),
    }
  }

  fn why(&self, words: &Words, untold: &Untold, refusal: &Refusal) -> Arc<str> {
    let (known, clock) = (&self.desk.known, &self.desk.clock);
    let settings = known.settings().get();
    let account = settings.account(&untold.by.account);
    let (FailureKind::AtLimit { until }, Some(account)) = (&refusal.kind, account) else {
      return words.told(&refusal.told);
    };
    let (account, model) = (("account", account.name.as_str()), model_in(&refusal.told));
    let until = match until {
      // Read by the minute only while it can still change what is said.
      Some(until) if *until <= clock.now() => return words.t_args("woken_tasks.was_at_limit", [account]),
      Some(until) => Some(words.until(*until, clock.by_the_minute(), &clock.zone())),
      None => None,
    };
    match (&until, &model) {
      (Some(until), Some(model)) => {
        let values = [account, ("model", model), ("until", &**until)];
        words.t_args("woken_tasks.model_at_limit_until", values)
      }
      (Some(until), None) => words.t_args("woken_tasks.at_limit_until", [account, ("until", &**until)]),
      (None, Some(model)) => words.t_args("woken_tasks.model_at_limit", [account, ("model", model)]),
      (None, None) => words.t_args("woken_tasks.at_limit", [account]),
    }
  }
}

fn why_stopped(words: &Words, clock: &Clock, agent: &str, failure: &Failure) -> Arc<str> {
  let FailureKind::AtLimit { until } = &failure.kind else {
    return words.told(&failure.told).trim_end_matches('.').into();
  };
  let agent = ("agent", agent);
  match until {
    // Read by the minute only while it can still change what is said.
    Some(until) if *until <= clock.now() => words.t_args("woken_tasks.agent_was_at_limit", [agent]),
    Some(until) => {
      let until = words.until(*until, clock.by_the_minute(), &clock.zone());
      words.t_args("woken_tasks.agent_at_limit_until", [agent, ("until", &*until)])
    }
    None => words.t_args("woken_tasks.agent_at_limit", [agent]),
  }
}

fn needs_another_account(known: &Known, chat: &OpenChat, key: Key, own: &With, refused: &FailureKind) -> bool {
  let is_gone = known
    .settings()
    .with(|settings| settings.account(&own.account).is_none());
  is_gone
    || match refused {
      FailureKind::AtLimit { .. } => is_used_up(known, own),
      FailureKind::SignedOut | FailureKind::KeyRefused => known
        .mend(&own.account, refused)
        .is_some_and(|mend| !is_mended(known, chat, key, &own.account, mend)),
      _ => false,
    }
}
