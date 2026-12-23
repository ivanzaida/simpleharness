//! Runs the turns of one chat and hears everybody who has something to say in it.
//!
//! All of it is written down by this one task, in the order in which it hears it. It never waits for a window.

use std::collections::HashSet;
use std::future::pending;
use std::sync::Arc;

use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use simpleharness_link::chat::{self as shown, What};
use simpleharness_link::turn::{Helped, HelperNews};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::changes::{self, COUNTING};
use super::database::{self, Session};
use super::history::{self, History};
use super::shared::{Shared, Waiting};
use super::{Answerer, ChatError};
use crate::agent::{self, AgentError};
use crate::event::{End, Ended, Event, Failure, FailureKind, Step};
use crate::question::{Asked, Question};
use crate::tools::change::News;
use crate::tools::{Image, delegate, find_tools};

/// A turn that is in the chat already and has to be worked on.
pub(super) struct Begin {
  /// The number of its entry.
  pub begun: u64,
  pub by: Answerer,
  pub stop: CancellationToken,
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

  /// What the agent needs to know. With `anew` it has no conversation of its own any more.
  async fn look_up(&self, shared: &Shared, anew: bool) -> Result<Known, ChatError> {
    // The database then has all that the agent has to know.
    shared.saved(self.begun).await?;
    let (chat, begun) = (shared.chat, self.begun);
    let (agent, account) = (self.by.name.clone(), self.by.account.clone());
    let known = shared.store.read(move |look| {
      let (session, last, lost) = match database::session(look, chat, &agent, &account)? {
        _ if anew => (None, None, begun),
        Some(Session { name: None, turn, .. }) => (None, None, turn),
        Some(Session { name, turn, .. }) => (name, Some(turn), 0),
        None => (None, None, 0),
      };
      let mut history = History::of(&agent, &account, last, lost);
      database::between(look, chat, last.unwrap_or(0), begun, |entry| history.add(entry))?;
      let (prompt, pictures) = history.told();
      let images = pictures
        .iter()
        .map(|picture| database::picture(look, chat, &picture.name));
      let images = images.filter_map(Result::transpose).collect::<Result<_, _>>()?;
      Ok(Known {
        session,
        prompt,
        images,
      })
    });
    Ok(known.await?)
  }
}

pub(super) struct Keeper {
  shared: Arc<Shared>,
  turns: mpsc::UnboundedReceiver<Begin>,
  helped: mpsc::Receiver<Helped>,
  /// Taken from there, and not written down yet.
  next_news: Option<Helped>,
  questions: mpsc::Receiver<Question>,
  changes: mpsc::Receiver<News>,
  turn: Option<Running>,
  /// One for each question that waits.
  waiting: FuturesUnordered<BoxFuture<'static, ()>>,
}

/// The turn that an agent works on.
struct Running {
  given: Begin,
  events: mpsc::Receiver<Event>,
  /// It was to go on in this one, or has named it since.
  session: Option<String>,
  goes_on: bool,
  /// The ids of its calls for a helper that the chat has by now.
  handed_on: HashSet<String>,
  /// It is sure that it has the message: it has said or done something, or the end of the turn shows it.
  heard: bool,
  /// It has named its conversation in this turn.
  named: bool,
  remembered: Option<String>,
}

impl Running {
  /// The conversation that the agent has now, if that is not saved yet.
  fn news(&mut self) -> Option<Session> {
    if !self.heard || self.session == self.remembered {
      return None;
    }
    self.remembered = self.session.clone();
    Some(self.given.session(Some(self.session.clone()?)))
  }
}

/// What an agent begins with, as the chat knows it.
struct Known {
  session: Option<String>,
  prompt: String,
  images: Vec<Image>,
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
    turns: mpsc::UnboundedReceiver<Begin>,
    helped: mpsc::Receiver<Helped>,
    questions: mpsc::Receiver<Question>,
    changes: mpsc::Receiver<News>,
  ) -> Self {
    Self {
      shared,
      turns,
      helped,
      next_news: None,
      questions,
      changes,
      turn: None,
      waiting: FuturesUnordered::new(),
    }
  }

  pub async fn run(mut self) {
    loop {
      // A helper has begun, and the call that wants it comes behind the answer that was heard just now.
      if self.next_news.is_some() {
        self.catch_up().await;
      }
      tokio::select! {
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
        Some(turn) = self.turns.recv() => self.begin(turn, false).await,
      }
    }
  }

  /// Writes down the steps that are here already, and then what helpers have done until now. Whatever comes on another way
  /// than the steps was sent after them: the words before a question, or the call for a helper before what that one does.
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

  /// Writes down what helpers have done until now, but only up to one that begins with a call which the chat does not have
  /// yet. Gives the id of that call. Without a turn there is none to wait for.
  fn tell_news(&mut self) -> Option<String> {
    while let Some(helped) = self.next_news.take().or_else(|| self.helped.try_recv().ok()) {
      if let (HelperNews::Begun { call, .. }, Some(turn)) = (&helped.what, &self.turn)
        && !turn.handed_on.contains(call)
      {
        let call = call.clone();
        self.next_news = Some(helped);
        return Some(call);
      }
      self.shared.append(What::Helped(helped));
    }
    None
  }

  /// Notes what a call is about to do to files, or writes down what it has done, and lets it go on then. While it does,
  /// nothing else is heard: so what comes after the change stands after it.
  async fn tell_change(&mut self, news: News) {
    let (note, what, written_down) = match news {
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
        written_down,
      } => (note, what, written_down),
    };
    let (list, gone) = {
      let state = self.shared.state();
      (state.files.clone(), state.gone)
    };
    if !gone {
      let told = changes::told(&self.shared, &COUNTING, &list, &what.who, what.files.clone()).await;
      self.shared.append_changed(note, what.call.clone(), told);
    }
    // Whether it can be saved is for the turn to find out. The files are changed, and the agent has to know.
    let _ = written_down.send(());
  }

  /// Lets the agent work.
  async fn begin(&mut self, given: Begin, anew: bool) {
    let Known {
      session,
      prompt,
      images,
    } = match given.look_up(&self.shared, anew).await {
      Ok(known) => known,
      Err(error) => {
        let failure = Failure {
          kind: FailureKind::Other,
          sentence: format!("The agent could not begin: {error}."),
        };
        return self.end(Ended::Failed(failure), None).await;
      }
    };
    let by = given.by.clone();
    let turn = agent::Turn {
      prompt,
      images,
      instructions: by.instructions,
      workspace: by.workspace,
      tools: by.tools,
      model: by.model,
      effort: by.effort,
      session: session.clone(),
    };
    self.turn = Some(Running {
      events: agent::start(by.agent, turn, given.stop.clone()),
      given,
      goes_on: session.is_some(),
      session,
      handed_on: HashSet::new(),
      heard: false,
      named: false,
      remembered: None,
    });
  }

  async fn hear(&mut self, event: Option<Event>) {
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
          Step::ToolCall(call) if call.tool == delegate::NAME => {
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
      Some(Event::End(End::Failed(AgentError::SessionLost { .. }))) if turn.goes_on && !turn.heard => {
        if let Some(turn) = self.turn.take() {
          let lost = turn.given.session(None);
          self.shared.change(|state| state.remember(lost));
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
    // Whoever asked in this turn no longer has to know. A question that is dropped means no.
    while self.questions.try_recv().is_ok() {}
    self.shared.change(|state| {
      session.into_iter().for_each(|session| state.remember(session));
      state.end(ended);
    });
    self.waiting.clear();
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
    let number = self.shared.change(|state| {
      let new = What::Asked { who, question }.into();
      state.turn.is_some().then(|| state.ask(new, waiting(answer)))
    });
    // It is from a turn that was stopped, and dropped here.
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
