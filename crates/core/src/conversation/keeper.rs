use std::collections::HashSet;
use std::future::pending;
use std::iter;
use std::mem::take;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use simpleharness_link::changes::Returning;
use simpleharness_link::chat::{self as shown, Begun, Compacted, Message, Picture, What};
use simpleharness_link::commands::Command;
use simpleharness_link::memory::Written;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Helped, HelperNews, Usage};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::back::Forgotten;
use super::changes::{self, COUNTING};
use super::compacting::{Compacts, NOTHING_RUNS, NoneRuns, Summary, failed};
use super::database::{self, Session};
use super::fill::{Fill, keep_window};
use super::history::{self, History};
use super::memory::{Around, Cover, SpelledOut};
use super::shared::{Asker, Instead, New, Shared, State, Waiting, WithFiles};
use super::{Answerer, ChatError, Reason, memory, plan_first};
use crate::agent::{self, AgentError, EarlierPicturesInWords, Fullness, Letters, Mail, Meanwhile, Part};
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
  /// Can be a memory in the middle of the turn.
  pub since: u64,
}

pub(super) enum Order {
  Begin(Box<Begin>),
  Compact(Box<Compacts>),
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
      turn: self.since,
    }
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
  First,
  Anew,
  GoesOn,
}

enum Wanted {
  Turn { reason: Reason, goes_on: bool },
  Memory { request: String },
}

struct ToldBefore<'a> {
  by: &'a Answerer,
  until: u64,
  anew: bool,
  wanted: Wanted,
  cover: Result<Cover, String>,
}

impl ToldBefore<'_> {
  async fn look_up(self, shared: &Shared) -> Result<Known, ChatError> {
    let Self {
      by,
      until,
      anew,
      wanted,
      cover,
    } = self;
    let (chat, begun) = (shared.chat, by.begun());
    let keeps = by.agent.keeps_what_was_cut_off();
    let (commands, changed_files) = (by.commands.clone(), shared.state().files.shown());
    let (cover, missed) = noting(cover);
    let known = shared.store.read(move |look| {
      let Begun { agent, account, .. } = &begun;
      let memory = memory::last(look, chat)?;
      let (session, last, lost) = match database::session(look, chat, agent, account)? {
        _ if anew => (None, None, until),
        // Its own conversation goes back to before the memory.
        Some(Session { turn, .. }) if turn < memory => (None, None, memory),
        Some(Session { name: None, turn, .. }) => (None, None, turn),
        Some(Session { name, turn, .. }) => (name, Some(turn), 0),
        None => (None, None, 0),
      };
      let mut history = History::of(agent, account, last, lost, keeps);
      history.knows_pictures(database::picture_sizes(look, chat)?);
      history.covers(cover.clone());
      if let Wanted::Memory { .. } = &wanted {
        history.tells_results();
      }
      database::between(look, chat, last.unwrap_or(0), until, |entry| history.add(entry))?;
      let (mut fill, mut spelled_out) = (None, None);
      match wanted {
        Wanted::Memory { request } => history.asks_for_summary(request),
        Wanted::Turn { reason, goes_on } => {
          match goes_on {
            true => history.turn_goes_on(),
            false if reason != Reason::TryAgain => history.is_about_what_the_app_said(),
            false => {}
          }
          fill = Some(Fill::look_up(look, chat, &begun)?);
          let plan = plan_first::look_up(look, chat)?;
          let told = |command: &Command, message: &str| {
            let mut changed_files = changed_files.clone();
            for file in &mut changed_files {
              file.path = cover(take(&mut file.path));
              file.from = file.from.take().map(|from| cover(from));
            }
            commands.told(command, message, &SoFar { changed_files, plan })
          };
          match history.spell_out(told) {
            Ok(told) => spelled_out = told,
            Err(why) => return Ok(Err(why)),
          }
        }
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
      let parts = loaded(history)?;
      if let Some(why) = missed.why() {
        return Ok(Err(Told::said(why.trim_end_matches('.'))));
      }
      Ok(Ok(Known {
        session,
        parts,
        in_words: in_words.map(|parts| {
          let (prompt, images) = in_one(&parts);
          EarlierPicturesInWords { prompt, images }
        }),
        fill: fill.unwrap_or_default(),
        spelled_out,
      }))
    });
    known.await?.map_err(ChatError::CannotBeUsed)
  }
}

/// A turn that tells nothing of the chat begins also if the secrets cannot be read.
struct Missed {
  why: Option<String>,
  is_wanted: Arc<AtomicBool>,
}

impl Missed {
  fn why(self) -> Option<String> {
    self.why.filter(|_| self.is_wanted.load(Ordering::Relaxed))
  }
}

fn noting(cover: Result<Cover, String>) -> (Cover, Missed) {
  let is_wanted = Arc::new(AtomicBool::default());
  let (cover, why) = match cover {
    Ok(cover) => (cover, None),
    Err(why) => {
      let is_wanted = is_wanted.clone();
      let notes = move |text: String| {
        is_wanted.fetch_or(!text.is_empty(), Ordering::Relaxed);
        text
      };
      (Arc::new(notes) as Cover, Some(why))
    }
  };
  (cover, Missed { why, is_wanted })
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
  compacting: Option<Compacting>,
  /// Only once the person has answered.
  compacts_later: Option<Answerer>,
  /// What the last command has told, also after its turn: that can be tried again.
  spelled_out: Option<SpelledOut>,
  room: (mpsc::UnboundedSender<Room>, mpsc::UnboundedReceiver<Room>),
  waiting: FuturesUnordered<BoxFuture<'static, ()>>,
}

struct Running {
  given: Begin,
  events: mpsc::Receiver<Event>,
  run: CancellationToken,
  session: Option<String>,
  goes_on: bool,
  handed_on: HashSet<String>,
  heard: bool,
  named: bool,
  remembered: Option<String>,
  fill: Fill,
  /// The memory is there, and what runs is only waited for: then the turn goes on from the memory.
  is_replaced: bool,
}

struct Compacting {
  compacts: Compacts,
  events: mpsc::Receiver<Event>,
  goes_on: bool,
  heard: bool,
  summary: Summary,
  held: Option<oneshot::Sender<()>>,
}

enum Room {
  Wanted {
    turn: u64,
    full: Fullness,
    wants: oneshot::Sender<bool>,
  },
  Made {
    turn: u64,
    /// Dropped if the agent is not to go on.
    goes_on: oneshot::Sender<()>,
  },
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
  around: Weak<dyn Around>,
  room: mpsc::UnboundedSender<Room>,
}

impl Letters for OfTurn {
  fn is_empty(&self) -> bool {
    let chat = self.chat.upgrade();
    chat.is_none_or(|chat| !chat.state().has_for(self.begun))
  }

  fn is_steered(&self) -> bool {
    let is_of_it = |state: &State| state.turn.as_ref().is_some_and(|turn| turn.begun == self.begun);
    let chat = self.chat.upgrade();
    chat.is_some_and(|chat| {
      let state = chat.state();
      is_of_it(&state) && state.is_steered()
    })
  }

  fn give(&self) -> BoxFuture<'_, Vec<Meanwhile>> {
    Box::pin(async {
      match self.chat.upgrade().zip(self.around.upgrade()) {
        Some((chat, around)) => chat.give(self.begun, &*around).await,
        None => Vec::new(),
      }
    })
  }

  fn can_make_room(&self) -> bool {
    true
  }

  fn wants_room(&self, full: Fullness) -> BoxFuture<'_, bool> {
    Box::pin(async move {
      let (wants, answer) = oneshot::channel();
      let turn = self.begun;
      let _ = self.room.send(Room::Wanted { turn, full, wants });
      answer.await.unwrap_or(false)
    })
  }

  fn make_room(&self) -> BoxFuture<'_, ()> {
    Box::pin(async move {
      let (goes_on, answer) = oneshot::channel();
      let turn = self.begun;
      let _ = self.room.send(Room::Made { turn, goes_on });
      if answer.await.is_err() {
        // It is about to be dropped, and must not ask its model meanwhile.
        pending::<()>().await;
      }
    })
  }
}

struct Known {
  session: Option<String>,
  parts: Vec<Part>,
  in_words: Option<EarlierPicturesInWords>,
  fill: Fill,
  spelled_out: Option<SpelledOut>,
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
      compacting: None,
      compacts_later: None,
      spelled_out: None,
      room: mpsc::unbounded_channel(),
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
        event = next(self.turn.as_mut().map(|turn| &mut turn.events)) => self.hear(event).await,
        event = next(self.compacting.as_mut().map(|compacting| &mut compacting.events)) => {
          self.hear_summary(event).await;
        }
        Some(room) = self.room.1.recv() => self.hear_of_room(room).await,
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
        Some(()) = self.waiting.next(), if !self.waiting.is_empty() => self.compact_after_answer().await,
        Some(order) = self.orders.recv() => match order {
          Order::Begin(turn) => self.begin(*turn, How::First).await,
          Order::Compact(compacts) => self.compact(*compacts, None, false).await,
          Order::GoBack(back) => self.go_back(*back).await,
        }
      }
    }
  }

  /// What comes on another way than the steps was sent after them: the words before a question, or the call for a
  /// helper before what that one does.
  async fn catch_up(&mut self) {
    self.shared.knows_secrets().await;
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
      News::Called { call, entry } => {
        let _ = entry.send(self.shared.state().messages_of_turn.get(&call).copied());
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
        // The next entries have the numbers of those that are gone.
        self.spelled_out = None;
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
            since: begun,
          };
          self.begin(given, How::First).await;
        }
      }
    }
  }

  async fn begin(&mut self, given: Begin, how: How) {
    if how != How::GoesOn {
      self.shared.begins(&given.by.name, &given.by.account);
    }
    self.compacts_later = None;
    let last = match how {
      How::GoesOn => self.shared.state().newest,
      How::First | How::Anew => given.begun,
    };
    let told = ToldBefore {
      by: &given.by,
      until: if how == How::GoesOn { last + 1 } else { last },
      anew: how == How::Anew,
      wanted: Wanted::Turn {
        reason: given.reason,
        goes_on: how == How::GoesOn,
      },
      cover: given.by.around.cover().await,
    };
    let known = async {
      // The database then has all that the agent has to know.
      self.shared.saved(last).await?;
      told.look_up(&self.shared).await
    };
    let Known {
      session,
      parts,
      in_words,
      fill,
      spelled_out,
    } = match known.await {
      Ok(known) => known,
      Err(error) => return self.end(Ended::Failed(not_begun(&error)), None).await,
    };
    let offers_history = given
      .by
      .tools
      .definitions()
      .iter()
      .any(|tool| tool.name == chat_history::NAME);
    self
      .shared
      .change(|state| state.suggestion_hears_of_beginning(offers_history));
    self.spelled_out = spelled_out.or(self.spelled_out.take());
    let turn = agent::Turn {
      covers: self.shared.covers(),
      ..turn_of(&given.by, session.clone(), parts, in_words)
    };
    let mail = Mail::new(OfTurn {
      chat: Arc::downgrade(&self.shared),
      begun: given.begun,
      around: Arc::downgrade(&given.by.around),
      room: self.room.0.clone(),
    });
    let run = given.stop.child_token();
    self.turn = Some(Running {
      events: agent::start_with_mail(given.by.agent.clone(), turn, mail, run.clone()),
      run,
      given,
      goes_on: session.is_some(),
      session,
      handed_on: HashSet::new(),
      heard: false,
      named: false,
      remembered: None,
      fill,
      is_replaced: false,
    });
  }

  async fn compact(&mut self, compacts: Compacts, held: Option<oneshot::Sender<()>>, anew: bool) {
    let cover = match compacts.by.around.cover().await {
      Ok(cover) => cover,
      Err(why) => return self.end_compacting(compacts, held, Err(failed(Told::said(why)))).await,
    };
    let told = ToldBefore {
      by: &compacts.by,
      until: compacts.begun,
      anew,
      wanted: Wanted::Memory {
        request: compacts.request(),
      },
      cover: Ok(cover),
    };
    let known = async {
      self.shared.saved(compacts.begun).await?;
      told.look_up(&self.shared).await
    };
    let Known {
      session,
      parts,
      in_words,
      ..
    } = match known.await {
      Ok(known) => known,
      Err(error) => {
        let failed = Compacted::Failed(not_begun(&error));
        return self.end_compacting(compacts, held, Err(failed)).await;
      }
    };
    let goes_on = session.is_some();
    let turn = turn_of(&compacts.by, session, parts, in_words);
    let turn = agent::Turn {
      tools: Arc::new(NoneRuns {
        tools: turn.tools,
        told: NOTHING_RUNS,
      }),
      leaves_no_trace: true,
      ..turn
    };
    let stop = compacts.stop.child_token();
    self.compacting = Some(Compacting {
      events: agent::start(compacts.by.agent.clone(), turn, stop.clone()),
      compacts,
      goes_on,
      heard: false,
      summary: Summary::new(stop),
      held,
    });
  }

  async fn hear_summary(&mut self, event: Option<Event>) {
    let Some(compacting) = &mut self.compacting else { return };
    let end = match event {
      Some(Event::Step(step)) => {
        compacting.heard |= history::shows_that_it_was_told(&step);
        compacting.summary.hear(&step);
        return;
      }
      Some(Event::Took(_)) => return,
      Some(Event::End(end)) => Some(end),
      None => None,
    };
    let Some(Compacting {
      compacts,
      goes_on,
      heard,
      summary,
      held,
      ..
    }) = self.compacting.take()
    else {
      return;
    };
    let made = match end {
      Some(End::Failed(AgentError::SessionLost { .. })) if goes_on && !heard => {
        // The turn that waits still has it, and says itself if it is gone.
        if !compacts.in_turn {
          compacts.by.tools.context_changed();
          let lost = compacts.session(compacts.begun);
          self.shared.change(|state| state.remember(lost));
        }
        return self.compact(compacts, held, true).await;
      }
      Some(End::Stopped) if compacts.stop.is_cancelled() => Err(Compacted::Stopped),
      Some(End::Failed(error)) => Err(Compacted::Failed((&error).into())),
      Some(End::Done | End::Stopped) => summary.done(&compacts.by.name),
      None => Err(Compacted::Interrupted),
    };
    self.end_compacting(compacts, held, made).await;
  }

  async fn end_compacting(
    &mut self,
    compacts: Compacts,
    held: Option<oneshot::Sender<()>>,
    written: Result<(Written, Option<Usage>), Compacted>,
  ) {
    let made = match written {
      Ok(written) => match compacts.by.around.cover().await {
        Ok(cover) => {
          let made = self
            .shared
            .made_memory(&compacts, written, cover, self.spelled_out.clone())
            .await;
          made.map_err(|error| failed(error.told()))
        }
        Err(why) => Err(failed(Told::said(why))),
      },
      Err(compacted) => Err(compacted),
    };
    let is_done = made.is_ok();
    if is_done {
      compacts.by.around.forget_what_was_read();
    }
    let compacted = made.map_or_else(|compacted| compacted, |memory| Compacted::Memory(memory.into()));
    let entry = self.shared.end_compacting(&compacts, compacted);
    self.refresh.notify_one();
    let Some(turn) = self.turn.as_mut().filter(|_| compacts.in_turn) else {
      return;
    };
    if is_done {
      (turn.given.since, turn.is_replaced) = (entry, true);
      turn.run.cancel();
    } else {
      turn.fill.came_to_nothing();
      if let Some(held) = held {
        let _ = held.send(());
      }
    }
  }

  async fn hear_of_room(&mut self, room: Room) {
    // The steps before it can still be on their way.
    self.catch_up().await;
    let of = |turn: u64| move |running: &&mut Running| running.given.begun == turn && !running.is_replaced;
    match room {
      Room::Wanted { turn, full, wants } => {
        let running = self.turn.as_mut().filter(of(turn));
        let is_full = running.is_some_and(|running| {
          if let Some(fits) = full.fits {
            running.fill.hears_of_window(fits);
          }
          running.fill.is_full(full.holds)
        });
        let _ = wants.send(is_full && !self.shared.state().asks_the_person());
      }
      Room::Made { turn, goes_on } => {
        let running = self.turn.as_mut().filter(of(turn)).filter(|_| !goes_on.is_closed());
        let by = running.map(|running| running.given.by.clone());
        let compacts = by.and_then(|by| self.shared.change(|state| state.compacts_in_turn(turn, by)));
        match compacts {
          Some(compacts) => self.compact(compacts, Some(goes_on), false).await,
          None => _ = goes_on.send(()),
        }
      }
    }
  }

  async fn compact_after_answer(&mut self) {
    if self.compacts_later.is_none() || self.shared.state().asks_the_person() {
      return;
    }
    let by = self.compacts_later.take();
    let compacts = self.shared.change(|state| {
      let by = by.filter(|_| !state.is_answering())?;
      state.compacts_after_turn(by)
    });
    if let Some(compacts) = compacts {
      self.compact(compacts, None, false).await;
    }
  }

  async fn go_on_from_memory(&mut self) {
    let Some(Running { given, handed_on, .. }) = self.turn.take() else {
      return;
    };
    self.shared.change(State::nobody_has);
    if given.stop.is_cancelled() {
      return self.end(Ended::Stopped, None).await;
    }
    if given.by.agent.takes_messages() {
      let meanwhile = self.shared.give(given.begun, &*given.by.around).await;
      self.shared.change(|state| {
        let numbers = meanwhile.iter().map(|message| message.number);
        numbers.for_each(|number| state.enter_meanwhile(number));
      });
    }
    self.begin(given, How::GoesOn).await;
    if let Some(turn) = &mut self.turn {
      turn.handed_on = handed_on;
    }
  }

  async fn hear(&mut self, event: Option<Event>) {
    if self.turn.as_ref().is_some_and(|turn| turn.is_replaced) {
      return match event {
        Some(Event::Step(_)) => {}
        Some(Event::Took(waiting)) => self.shared.change(|state| state.enter_meanwhile(waiting)),
        Some(Event::End(_)) | None => self.go_on_from_memory().await,
      };
    }
    if let (Some(Event::Step(Step::ToolResult { id, .. })), Some(turn)) = (&event, &self.turn)
      && turn.handed_on.contains(id)
    {
      // All that the helper did was sent before the answer, its end as well.
      self.tell_news();
    }
    self.shared.knows_secrets().await;
    let Some(turn) = &mut self.turn else { return };
    match event {
      Some(Event::Step(step)) => {
        let mut step = find_tools::shown(step);
        if let Step::ToolCall(call) = &mut step {
          turn.given.by.around.hide(&mut call.arguments);
        }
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
        turn.fill.hear(&step);
        let window = match &step {
          Step::Usage(Usage {
            context_window: Some(tokens),
            ..
          }) if turn.fill.hears_of_window(*tokens) => Some((turn.given.by.begun(), *tokens)),
          _ => None,
        };
        let session = turn.news();
        let new = What::Step(step).into();
        self.shared.change(|state| {
          // Together with this entry, so that both are saved or neither.
          session.into_iter().for_each(|session| state.remember(session));
          state.append(new);
        });
        if let Some((by, tokens)) = window {
          let keep = self.shared.store.write(move |change| keep_window(change, &by, tokens));
          if let Err(error) = keep.await {
            tracing::warn!(%error, "it cannot be saved how much a model holds");
          }
        }
      }
      Some(Event::Took(waiting)) => self.shared.change(|state| state.enter_meanwhile(waiting)),
      Some(Event::End(End::Failed(AgentError::SessionLost { .. }))) if turn.goes_on && !turn.heard => {
        if let Some(turn) = self.turn.take() {
          turn.given.by.tools.context_changed();
          let lost = turn.given.session(None);
          self.shared.change(|state| {
            state.remember(lost);
            state.nobody_has();
          });
          self.begin(turn.given, How::Anew).await;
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
    // Both are stopped at the same time, and what stands in the turn has to be over first.
    if let Some(Compacting { compacts, .. }) = self.compacting.take() {
      self.shared.end_compacting(&compacts, Compacted::Stopped);
    }
    let turn = self.turn.take();
    let hidden = turn.as_ref().and_then(|turn| turn.given.by.around.count_of_hidden());
    let full = turn.filter(|turn| turn.fill.wants_memory() && !turn.given.stop.is_cancelled());
    let full = full.map(|turn| turn.given.by).filter(|_| ended == Ended::Done);
    self.tell_news();
    // Of a call that was stopped while it changed files. If it is still about it, that comes after the end.
    while let Ok(news) = self.changes.try_recv() {
      self.tell_change(news).await;
    }
    // Whoever asked in this turn no longer has to know, but a helper can go on. A question that is dropped means no.
    let asked: Vec<_> = iter::from_fn(|| self.questions.try_recv().ok()).collect();
    let compacts = self.shared.change(|state| {
      session.into_iter().for_each(|session| state.remember(session));
      state.suggestion_hears_of_hidden(hidden);
      state.end(ended);
      let by = full?;
      if state.asks_the_person() {
        self.compacts_later = Some(by);
        return None;
      }
      state.compacts_after_turn(by)
    });
    self.refresh.notify_one();
    asked.into_iter().for_each(|question| self.ask(question));
    if let Some(compacts) = compacts {
      self.compact(compacts, None, false).await;
    }
  }

  fn ask(&mut self, mut question: Question) {
    self.shared.state().masks.question(&mut question);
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

async fn next(events: Option<&mut mpsc::Receiver<Event>>) -> Option<Event> {
  match events {
    Some(events) => events.recv().await,
    None => pending().await,
  }
}

fn not_begun(error: &ChatError) -> Failure {
  Failure {
    kind: FailureKind::Other,
    told: told!("chat.not_begun", why = error.told()),
  }
}

fn turn_of(
  by: &Answerer,
  session: Option<String>,
  parts: Vec<Part>,
  in_words: Option<EarlierPicturesInWords>,
) -> agent::Turn {
  let (prompt, images) = in_one(&parts);
  let by = by.clone();
  agent::Turn {
    prompt,
    images,
    instructions: by.instructions,
    workspace: by.workspace,
    tools: by.tools,
    model: by.model,
    effort: by.effort,
    session,
    leaves_no_trace: false,
    covers: None,
    in_words,
    parts,
  }
}
