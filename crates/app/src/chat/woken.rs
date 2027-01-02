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
use simpleharness_ui::mail::{Leads, Message, Name, Pressed, Writer};
use simpleharness_ui::motion::unfolds;
use simpleharness_ui::output::in_place_of_output;
use simpleharness_ui::signals::set;
use simpleharness_ui::step::Opens;
use simpleharness_ui::theme::Space;
use simpleharness_ui::woken::{self as drawn, Press, Subject, Tells, Why};

use super::end::again::{free_of_its_agent, is_used_up, model_in};
use super::end::mended::is_mended;
use super::mail::{title_or_new, turns};
use super::step::output::AnsweredProps;
use super::step::with_command;
use super::title::TitleNow;
use super::transcript::reading::Reading;
use super::transcript::under::BETWEEN_BLOCKS;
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
      let is_mail = |at: usize| matches!(woken.by.get(at), Some(WokenBy::Mail(_)));
      let above = match at.checked_sub(1) {
        None => 0.0,
        Some(before) if is_mail(before) || is_mail(at) => BETWEEN_BLOCKS,
        Some(_) => Space::Sm.px(),
      };
      let one = ctx.mount_keyed::<One>(&of, props);
      let one = Column::new()
        .width(ALL)
        .overflow_visible()
        .padding_top(above)
        .child(one);
      Element::from(one).key(of)
    });
    let lines: Vec<Element> = lines.collect();
    Column::new().width(ALL).overflow_visible().with_children(lines)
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

#[derive(Clone, Default)]
struct WholeMessages(BTreeSet<usize>);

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
  is_whole: Memo<bool>,
  title_here: TitleNow,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  on_message: Arc<dyn Fn(Pressed) + Send + Sync>,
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
          Party::Chat { chat, .. } => known.leads_to(*chat),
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
    let whole = chat.own::<WholeMessages>(key);
    let is_whole = {
      let whole = whole.clone();
      ctx.memo(move || whole.with(|WholeMessages(whole)| whole.contains(&at)))
    };
    let is_being_told = chat.own::<IsBeingTold>(key);
    let (tells, element, reading) = (Now::default(), ElementRef::new(), ctx.use_context::<Reading>());
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (desk, element, reading) = (desk.clone(), element.clone(), reading.clone());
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
    let on_message = {
      let (on_press, element) = (on_press.clone(), element.clone());
      Arc::new(move |press| match press {
        Pressed::To | Pressed::Writer => on_press(Press::Opens),
        Pressed::Tells => on_press(Press::Tells),
        Pressed::Folds => {
          let was_whole = whole.with_untracked(|WholeMessages(whole)| whole.contains(&at));
          turns(reading.as_ref(), &element, was_whole);
          whole.update(|WholeMessages(whole)| {
            if !whole.remove(&at) {
              whole.insert(at);
            }
          });
        }
      })
    };
    Self {
      desk,
      title: TitleNow::default(),
      title_here: TitleNow::default(),
      is_whole,
      on_message,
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
      WokenBy::Mail(mail) => {
        let message = Message {
          id: id.into(),
          from: Some(self.writer(&words, &chat, &mail)),
          to: self.reader(&words, &chat, &mail),
          says: mail.text.into(),
          became: None,
          untold,
          is_open: self.is_whole.get(),
          on_press: self.on_message.clone(),
        };
        return Column::new()
          .width(ALL)
          .overflow_visible()
          .ref_element(self.element.clone())
          .child(Element::from(message));
      }
      WokenBy::Helper(_) | WokenBy::File(_) => {
        let (of, happened) = match of {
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
          WokenBy::Task(_) | WokenBy::Mail(_) => unreachable!("they are drawn by themselves"),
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
      let printed = if of.printed.trim().is_empty() {
        in_place_of_output(&output, &words.t("transcript.no_longer_runs"))
      } else {
        let answered = AnsweredProps {
          id: output.into(),
          label: words.t_args("transcript.printed", [("command", &of.command)]),
          answer: Some(Arc::new(ToolAnswer::ok(&*of.printed))),
        };
        answered.mount(ctx)
      };
      with_command(&id, of.said.as_ref().map(|said| &*said.command), printed)
    });
    let line = drawn::Woken {
      id: id.into(),
      of: of.said.map_or(Subject::Command(of.command), Subject::Said),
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
  fn writer(&self, words: &Words, chat: &OpenChat, mail: &Mail) -> Writer {
    let (agent, says) = match &mail.from {
      Party::Chat { chat, title, agent } => {
        let now = self.title.get(&self.desk.known, *chat).unwrap_or_else(|| title.clone());
        (agent.clone(), title_or_new(words, &now))
      }
      Party::Helper { helper, name } => (agent_of(chat, *helper).unwrap_or_default(), name.as_str().into()),
      Party::Agent(agent) => (agent.clone(), "".into()),
    };
    Writer {
      agent: agent.into(),
      place: Name {
        says,
        leads: self.leads(),
      },
    }
  }

  fn leads(&self) -> Leads {
    match self.has_pane.get() {
      true => Leads::There,
      false => Leads::Nowhere,
    }
  }

  fn reader(&self, words: &Words, chat: &OpenChat, mail: &Mail) -> Name {
    let title = || self.title_here.get(&self.desk.known, chat.number.get()?);
    let says = match (&mail.from, &mail.to) {
      (Party::Chat { .. }, _) => title_or_new(words, &title().unwrap_or_default()),
      (_, Party::Agent(agent)) => agent.as_str().into(),
      (_, Party::Helper { name, .. } | Party::Chat { title: name, .. }) => name.as_str().into(),
    };
    Name {
      says,
      leads: self.leads(),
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
