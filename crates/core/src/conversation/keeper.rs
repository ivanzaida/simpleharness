use std::collections::HashSet;
use std::future::pending;
use std::iter;
use std::sync::{Arc, Weak};

use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use simpleharness_link::changes::Returning;
use simpleharness_link::chat::{self as shown, Compacted, Message, Picture, What};
use simpleharness_link::told;
use simpleharness_link::turn::{Helped, HelperNews};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::back::Forgotten;
use super::changes::{self, COUNTING};
use super::compacting::{Compacts, NOTHING_RUNS, NoneRuns, Summary};
use super::database::{self, Session};
use super::history::{self, History};
use super::shared::{Asker, Instead, New, Shared, Waiting, WithFiles};
use super::{Answerer, ChatError, Reason, plan_first};
use crate::agent::{self, AgentError, EarlierPicturesInWords, Letters, Mail, Meanwhile, Part};
use crate::commands::SoFar;
use crate::event::{End, Ended, Event, Failure, FailureKind, Step};
use crate::question::{Asked, Question};
use crate::tools::change::News;
use crate::tools::{Image, chat_history, delegate, find_tools, send_message};

pub(super) struct Begin {
  pub begun: u64,
  pub by: Answerer,
  pub reason: Reason,
  pub stop: CancellationToken,
  pub compacts: Option<Compacts>,
}

pub(super) enum Order {
  Begin(Box<Begin>),
  GoBack(Box<GoBack>),
}

pub(super) struct GoBack {
  pub before: u64,
  pub instead: Option<(New, Answerer)>,
  pub with: WithFiles,
  pub forget: Box<dyn FnOnce(&Forgotten) + Send>,
  pub done: oneshot::Sender<Result<(Message, Vec<Returning>), ChatError>>,
}

impl Begin {
  fn session(&self, name: Option<String>) -> Session {
    Session {
      agent: self.by.name.clone(),
      account: self.by.account.clone(),
      name,
      turn: self.begun,
    }
  }

  /// With `anew` the agent has no conversation of its own any more.
  async fn look_up(&self, shared: &Shared, anew: bool) -> Result<Known, ChatError> {
    // The database then has all that the agent has to know.
    shared.saved(self.begun).await?;
    let (chat, begun) = (shared.chat, self.begun);
    let (agent, account) = (self.by.name.clone(), self.by.account.clone());
    let keeps = self.by.agent.keeps_what_was_cut_off();
    let tries_again = self.reason == Reason::TryAgain;
    let request = self.compacts.as_ref().map(Compacts::request);
    let (commands, changed_files) = (self.by.commands.clone(), shared.state().files.shown());
    let known = shared.store.read(move |look| {
      let (session, last, lost) = match database::session(look, chat, &agent, &account)? {
        _ if anew => (None, None, begun),
        Some(Session { name: None, turn, .. }) => (None, None, turn),
        Some(Session { name, turn, .. }) => (name, Some(turn), 0),
        None => (None, None, 0),
      };
      let mut history = History::of(&agent, &account, last, lost, keeps);
      database::between(look, chat, last.unwrap_or(0), begun, |entry| history.add(entry))?;
      if let Some(request) = request {
        history.asks_for_summary(request);
      }
      if !tries_again {
        history.is_about_what_the_app_said();
      }
      let plan = plan_first::look_up(look, chat)?;
      let so_far = SoFar { changed_files, plan };
      if let Err(why) = history.spell_out(|command, message| commands.told(command, message, &so_far)) {
        return Ok(Err(why));
      }
      let load = |pictures: Vec<Picture>| {
        let images = pictures
          .iter()
          .map(|picture| database::picture(look, chat, &picture.name));
        images.filter_map(Result::transpose).collect::<Result<_, _>>()
      };
      let loaded = |history: History| {
        let parts = history.told().into_iter().map(|part| {
          Ok(Part {
            text: part.text,
            images: load(part.images)?,
            is_earlier: part.is_earlier,
            is_from_app: part.is_from_app,
          })
        });
        parts.collect::<rusqlite::Result<Vec<_>>>()
      };
      let in_words = history.without_earlier_pictures().map(loaded).transpose()?;
      Ok(Ok(Known {
        session,
        parts: loaded(history)?,
        in_words: in_words.map(|parts| {
          let (prompt, images) = in_one(&parts);
          EarlierPicturesInWords { prompt, images }
        }),
      }))
    });
    known.await?.map_err(ChatError::CannotBeUsed)
  }
}

pub(super) struct Keeper {
  shared: Arc<Shared>,
  orders: mpsc::UnboundedReceiver<Order>,
  helped: mpsc::Receiver<Helped>,
  next_news: Option<Helped>,
  questions: mpsc::Receiver<Question>,
  changes: mpsc::Receiver<News>,
  refresh: Arc<Notify>,
  turn: Option<Running>,
  waiting: FuturesUnordered<BoxFuture<'static, ()>>,
}

struct Running {
  given: Begin,
  events: mpsc::Receiver<Event>,
  session: Option<String>,
  goes_on: bool,
  handed_on: HashSet<String>,
  heard: bool,
  named: bool,
  remembered: Option<String>,
  summary: Option<Summary>,
}

impl Running {
  fn news(&mut self) -> Option<Session> {
    if !self.heard || self.session == self.remembered {
      return None;
    }
    self.remembered = self.session.clone();
    Some(self.given.session(Some(self.session.clone()?)))
  }
}

/// It holds nothing, for an agent can keep it for as long as it likes.
struct OfTurn {
  chat: Weak<Shared>,
  begun: u64,
}

impl Letters for OfTurn {
  fn is_empty(&self) -> bool {
    let chat = self.chat.upgrade();
    chat.is_none_or(|chat| !chat.state().has_for(self.begun))
  }

  fn give(&self) -> BoxFuture<'_, Vec<Meanwhile>> {
    Box::pin(async {
      match self.chat.upgrade() {
        Some(chat) => chat.give(self.begun).await,
        None => Vec::new(),
      }
    })
  }
}

struct Known {
  session: Option<String>,
  parts: Vec<Part>,
  in_words: Option<EarlierPicturesInWords>,
}

fn in_one(parts: &[Part]) -> (String, Vec<Image>) {
  let images = parts.iter().flat_map(|part| part.images.clone());
  (history::in_one(parts), images.collect())
}

impl Drop for Keeper {
  /// Whoever waits for something in this chat would wait forever.
  fn drop(&mut self) {
    self.shared.close();
  }
}

impl Keeper {
  pub fn new(
    shared: Arc<Shared>,
    orders: mpsc::UnboundedReceiver<Order>,
    helped: mpsc::Receiver<Helped>,
    questions: mpsc::Receiver<Question>,
    changes: mpsc::Receiver<News>,
    refresh: Arc<Notify>,
  ) -> Self {
    Self {
      shared,
      orders,
      helped,
      next_news: None,
      questions,
      changes,
      refresh,
      turn: None,
      waiting: FuturesUnordered::new(),
    }
  }

  pub async fn run(mut self) {
    let mut checks = FuturesUnordered::new();
    loop {
      // A helper has begun, and the call that wants it comes behind the answer that was heard just now.
      if self.next_news.is_some() {
        self.catch_up().await;
      }
      tokio::select! {
        () = self.refresh.notified(), if checks.is_empty() => {
          checks.push(changes::disk::inspect(self.shared.state().files.clone()));
        }
        Some((before, after)) = checks.next(), if !checks.is_empty() => {
          if !self.shared.refresh_files(&before, after) {
            self.refresh.notify_one();
          }
        }
        event = next(&mut self.turn) => self.hear(event).await,
        Some(helped) = self.helped.recv() => {
          self.next_news = Some(helped);
          self.catch_up().await;
        }
        Some(question) = self.questions.recv() => {
          self.catch_up().await;
          self.ask(question);
        }
        Some(news) = self.changes.recv() => {
          self.catch_up().await;
          self.tell_change(news).await;
        }
        Some(()) = self.waiting.next(), if !self.waiting.is_empty() => {}
        Some(order) = self.orders.recv() => match order {
          Order::Begin(turn) => self.begin(*turn, false).await,
          Order::GoBack(back) => self.go_back(*back).await,
        }
      }
    }
  }

  /// What comes on another way than the steps was sent after them: the words before a question, or the call for a
  /// helper before what that one does.
  async fn catch_up(&mut self) {
    self.hear_steps().await;
    while let Some(call) = self.tell_news() {
      // Its step was sent before the helper began, but maybe after the last look.
      self.hear_steps().await;
      // If it is still not here, this agent tells us of it later or under another id, and nobody knows how long to wait.
      if let Some(turn) = &mut self.turn {
        turn.handed_on.insert(call);
      }
    }
  }

  async fn hear_steps(&mut self) {
    let here = self.turn.as_ref().map_or(0, |turn| turn.events.len());
    for _ in 0..here {
      let Some(Ok(event)) = self.turn.as_mut().map(|turn| turn.events.try_recv()) else {
        return;
      };
      self.hear(Some(event)).await;
    }
  }

  /// Goes only up to a helper that begins with a call which the chat does not have yet, and gives the id of that call.
  fn tell_news(&mut self) -> Option<String> {
    while let Some(helped) = self.next_news.take().or_else(|| self.helped.try_recv().ok()) {
      if let (HelperNews::Begun { call, .. }, Some(turn)) = (&helped.what, &self.turn)
        && !turn.handed_on.contains(call)
      {
        let call = call.clone();
        self.next_news = Some(helped);
        return Some(call);
      }
      self.shared.append_helped(helped);
    }
    None
  }

  /// Nothing else is heard meanwhile: so what comes after the change stands after it.
  async fn tell_change(&mut self, news: News) {
    let (note, what, modified, written_down) = match news {
      News::Begins { what, noted } => {
        // If the call no longer waits, it has done nothing, and the next runner sees that.
        let _ = noted.send(self.shared.note(what).await);
        return;
      }
      News::Refused { note, forgotten } => {
        self.shared.forget(note).await;
        let _ = forgotten.send(());
        return;
      }
      News::Made {
        note,
        what,
        modified,
        written_down,
      } => (note, what, modified, written_down),
    };
    let (list, gone) = {
      let state = self.shared.state();
      (state.files.clone(), state.gone)
    };
    if !gone {
      let mut told = changes::told(&self.shared, &COUNTING, &list, &what.who, what.files.clone()).await;
      told.files.written(&what.files, modified);
      told.kept.add_new_folders(&what.new_folders);
      self.shared.append_changed(note, what.call.clone(), told);
    }
    // Whether it can be saved is for the turn to find out. The files are changed, and the agent has to know.
    let _ = written_down.send(());
  }

  /// Nothing else is heard until it is done, also when nobody waits for it any more.
  async fn go_back(&mut self, back: GoBack) {
    self.catch_up().await;
    let stop = CancellationToken::new();
    let (instead, by) = match back.instead {
      Some((said, by)) => {
        let instead = Instead {
          said,
          by: by.clone(),
          stop: stop.clone(),
        };
        (Some(instead), Some(by))
      }
      None => (None, None),
    };
    match self.shared.go_back(back.before, instead, back.with).await {
      Err(error) => _ = back.done.send(Err(error)),
      Ok(went_back) => {
        self.refresh.notify_one();
        (back.forget)(&went_back.helpers);
        let _ = back.done.send(Ok((went_back.message, went_back.stay_after_all)));
        if let (Some(begun), Some(by)) = (went_back.begun, by) {
          let reason = Reason::Person;
          let given = Begin {
            begun,
            by,
            reason,
            stop,
            compacts: None,
          };
          self.begin(given, false).await;
        }
      }
    }
  }

  async fn begin(&mut self, given: Begin, anew: bool) {
    // Not of a summing up: what the turn before has come to is still to be told.
    if given.compacts.is_none() {
      self.shared.begins(&given.by.name, &given.by.account);
    }
    let Known {
      session,
      parts,
      in_words,
    } = match given.look_up(&self.shared, anew).await {
      Ok(known) => known,
      Err(error) => {
        let failure = Failure {
          kind: FailureKind::Other,
          told: told!("chat.not_begun", why = error.told()),
        };
        return match given.compacts {
          Some(_) => self.end_compacting(given, Compacted::Failed(failure)),
          None => self.end(Ended::Failed(failure), None).await,
        };
      }
    };
    let by = given.by.clone();
    let compacts = given.compacts.is_some();
    if !compacts {
      let offers_history = by
        .tools
        .definitions()
        .iter()
        .any(|tool| tool.name == chat_history::NAME);
      self
        .shared
        .change(|state| state.suggestion_hears_of_tools(offers_history));
    }
    let (prompt, images) = in_one(&parts);
    let turn = agent::Turn {
      prompt,
      images,
      instructions: by.instructions,
      workspace: by.workspace,
      tools: if compacts {
        Arc::new(NoneRuns {
          tools: by.tools,
          told: NOTHING_RUNS,
        })
      } else {
        by.tools
      },
      model: by.model,
      effort: by.effort,
      session: session.clone(),
      leaves_no_trace: compacts,
      in_words,
      parts,
    };
    let mail = match compacts {
      true => Mail::default(),
      false => Mail::new(OfTurn {
        chat: Arc::downgrade(&self.shared),
        begun: given.begun,
      }),
    };
    let stop = given.stop.child_token();
    self.turn = Some(Running {
      events: agent::start_with_mail(by.agent, turn, mail, stop.clone()),
      given,
      goes_on: session.is_some(),
      session,
      handed_on: HashSet::new(),
      heard: false,
      named: false,
      remembered: None,
      summary: compacts.then(|| Summary::new(stop)),
    });
  }

  async fn hear_summary(&mut self, event: Option<Event>) {
    let Some(Running {
      goes_on,
      heard,
      summary: Some(summary),
      ..
    }) = &mut self.turn
    else {
      return;
    };
    let end = match event {
      Some(Event::Step(step)) => {
        *heard |= history::shows_that_it_was_told(&step);
        summary.hear(&step);
        return;
      }
      Some(Event::Took(_)) => return,
      Some(Event::End(End::Failed(AgentError::SessionLost { .. }))) if *goes_on && !*heard => {
        if let Some(turn) = self.turn.take() {
          let lost = turn.given.session(None);
          self.shared.change(|state| state.remember(lost));
          self.begin(turn.given, true).await;
        }
        return;
      }
      Some(Event::End(end)) => Some(end),
      None => None,
    };
    let Some(Running {
      given,
      summary: Some(summary),
      ..
    }) = self.turn.take()
    else {
      return;
    };
    let compacted = match end {
      Some(End::Stopped) if given.stop.is_cancelled() => Compacted::Stopped,
      Some(End::Failed(error)) => Compacted::Failed((&error).into()),
      Some(End::Done | End::Stopped) => summary.done(&given.by.name),
      None => Compacted::Interrupted,
    };
    self.end_compacting(given, compacted);
  }

  fn end_compacting(&mut self, given: Begin, compacted: Compacted) {
    if let (Compacted::Done { .. }, Some(compacts)) = (&compacted, given.compacts) {
      (compacts.forget_what_was_read)();
    }
    let session = Session {
      agent: given.by.name,
      account: given.by.account,
      name: None,
      turn: given.begun,
    };
    self.shared.end_compacting(compacted, session);
    self.refresh.notify_one();
  }

  async fn hear(&mut self, event: Option<Event>) {
    if self.turn.as_ref().is_some_and(|turn| turn.summary.is_some()) {
      return self.hear_summary(event).await;
    }
    if let (Some(Event::Step(Step::ToolResult { id, .. })), Some(turn)) = (&event, &self.turn)
      && turn.handed_on.contains(id)
    {
      // All that the helper did was sent before the answer, its end as well.
      self.tell_news();
    }
    let Some(turn) = &mut self.turn else { return };
    match event {
      Some(Event::Step(step)) => {
        let step = find_tools::shown(step);
        match &step {
          Step::Session(name) => {
            turn.session = Some(name.clone());
            turn.named = true;
          }
          Step::ToolCall(call) if [delegate::NAME, send_message::NAME].contains(&&*call.tool) => {
            turn.handed_on.insert(call.id.clone());
          }
          _ => {}
        }
        turn.heard |= history::shows_that_it_was_told(&step);
        let session = turn.news();
        let new = What::Step(step).into();
        self.shared.change(|state| {
          // Together with this entry, so that both are saved or neither.
          session.into_iter().for_each(|session| state.remember(session));
          state.append(new);
        });
      }
      Some(Event::Took(waiting)) => self.shared.change(|state| state.enter_meanwhile(waiting)),
      Some(Event::End(End::Failed(AgentError::SessionLost { .. }))) if turn.goes_on && !turn.heard => {
        if let Some(turn) = self.turn.take() {
          let lost = turn.given.session(None);
          self.shared.change(|state| {
            state.remember(lost);
            state.nobody_has();
          });
          self.begin(turn.given, true).await;
        }
      }
      Some(Event::End(end)) => {
        let ended = (&end).into();
        turn.heard |= history::has_arrived(turn.named, &ended);
        let session = turn.news();
        self.end(ended, session).await;
      }
      // `agent::start` always sends an end, unless the whole runner is going down.
      None => self.end(Ended::Interrupted, None).await,
    }
  }

  async fn end(&mut self, ended: Ended, session: Option<Session>) {
    self.turn = None;
    self.tell_news();
    // Of a call that was stopped while it changed files. If it is still about it, that comes after the end.
    while let Ok(news) = self.changes.try_recv() {
      self.tell_change(news).await;
    }
    // Whoever asked in this turn no longer has to know, but a helper can go on. A question that is dropped means no.
    let asked: Vec<_> = iter::from_fn(|| self.questions.try_recv().ok()).collect();
    self.shared.change(|state| {
      session.into_iter().for_each(|session| state.remember(session));
      state.end(ended);
    });
    self.refresh.notify_one();
    asked.into_iter().for_each(|question| self.ask(question));
  }

  fn ask(&mut self, question: Question) {
    match question {
      Question::Approval(asked) => {
        let shown = shown::Question::Approval(asked.what.shown());
        let request = asked.what.clone();
        self.wait(asked, shown, |answer| Waiting::Approval(request, answer));
      }
      Question::Choices(asked) => {
        let choices = asked.what.clone();
        let shown = shown::Question::Choices(choices.clone());
        self.wait(asked, shown, |answer| Waiting::Choices(choices, answer));
      }
      Question::Plan(asked) => {
        let shown = shown::Question::Plan(asked.what.clone());
        self.wait(asked, shown, Waiting::Plan);
      }
      Question::InPage(asked) => {
        let shown = shown::Question::InPage(asked.what.clone());
        self.wait(asked, shown, Waiting::InPage);
      }
      Question::ToRun(asked) => {
        let shown = shown::Question::ToRun(asked.what.clone());
        self.wait(asked, shown, Waiting::ToRun);
      }
      Question::OfScript(asked) => {
        let asks = asked.what.clone();
        let shown = shown::Question::OfScript(asks.clone());
        self.wait(asked, shown, |answer| Waiting::OfScript(asks, answer));
      }
      Question::GoesOn(asked) => {
        let shown = shown::Question::GoesOn(asked.what.clone());
        self.wait(asked, shown, Waiting::GoesOn);
      }
      Question::NewChat(asked) => {
        let suggested = asked.what.clone();
        let shown = shown::Question::NewChat(suggested.clone());
        self.wait(asked, shown, |answer| Waiting::NewChat(suggested, answer));
      }
    }
  }

  fn wait<Q: Send + 'static, A: Send + 'static>(
    &mut self,
    mut asked: Asked<Q, A>,
    question: shown::Question,
    waiting: impl FnOnce(oneshot::Sender<A>) -> Waiting,
  ) {
    let (answer, answered) = oneshot::channel();
    let who = asked.who.clone();
    let asker = Asker::of(&who, &question);
    let number = self.shared.change(|state| {
      state
        .is_at_work(asker)
        .then(|| state.ask(who, question, waiting(answer)))
    });
    // It is from a turn or a run that was stopped, and dropped here.
    let Some(number) = number else { return };
    let shared = self.shared.clone();
    self.waiting.push(Box::pin(async move {
      tokio::select! {
        biased;
        answer = answered => {
          if let Ok(answer) = answer {
            asked.answer(answer);
          }
        }
        () = asked.withdrawn() => shared.change(|state| state.withdraw(number)),
      }
    }));
  }
}

async fn next(turn: &mut Option<Running>) -> Option<Event> {
  match turn {
    Some(turn) => turn.events.recv().await,
    None => pending().await,
  }
}
