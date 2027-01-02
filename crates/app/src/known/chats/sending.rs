use std::mem;
use std::pin::pin;
use std::sync::{Arc, Weak};

use futures_util::future::{BoxFuture, join};
use simpleharness_link::chat::{ChatId, Message};
use simpleharness_link::commands::Command;
use simpleharness_link::later::When;
use simpleharness_link::messages::{Ask, Refusal, Reply, With};
use simpleharness_link::told;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::signals::{set, until};
use tokio::sync::oneshot;
use tokio::task::yield_now;
use tokio_util::sync::CancellationToken;

use super::{OnItsWay, delete, list, show_again, stand};
use crate::chat::message_box::editing::goes_into_the_draft;
use crate::chat::message_box::in_turn::in_turn;
use crate::chat::message_box::just_put::is_put;
use crate::chat::message_box::sent::{as_it_was_sent, begins, leaves_the_box, typed_since};
use crate::chat::message_box::through::forgets_copies;
use crate::chat::slash::as_sent;
use crate::known::chats::list::List;
use crate::known::chats::stand::Stand;
use crate::known::connection::{No, another, asking, not_there};
use crate::known::{Editing, Edits, Inner, Known, OpenChat, lock, remembered};
use crate::place::Place;

pub fn waits(chat: &OpenChat, when: Option<When>, steer: bool) -> bool {
  let (Some(known), Some(with)) = (chat.known.upgrade(), chat.sends_with()) else {
    return false;
  };
  {
    let mut keeping = lock(&chat.keeping);
    keeping.waits_on = Some((known.places.now().get_untracked(), with));
    keeping.goes_at = when;
    keeping.steer = steer;
  }
  begins(chat);
  chat.sending.set(true);
  true
}

pub fn waits_no_more(chat: &OpenChat) {
  {
    let mut keeping = lock(&chat.keeping);
    keeping.steer = false;
    (keeping.waits_on, keeping.goes_at) = (None, None);
  }
  typed_since(chat).ends();
  chat.sending.set(false);
  // Meanwhile a page of another project can have been opened, and it has left this chat in its own.
  if let Some(known) = chat.known.upgrade().map(Known) {
    show_again(&known);
  }
}

pub fn send(chat: &OpenChat) {
  let Some(known) = chat.known.upgrade().map(Known) else {
    return;
  };
  let waiting = lock(&chat.keeping).waits_on.clone();
  let (page, with) = match waiting {
    Some(sent) => sent,
    None => {
      let Some(with) = chat.sends_with() else { return };
      (known.0.places.now().get_untracked(), with)
    }
  };
  let editing = chat.editing.get_untracked();
  let draft = as_it_was_sent(chat);
  let pictures = draft.pictures.get_untracked();
  let (text, command) = as_sent(chat, &draft);
  let message = Message {
    text,
    images: pictures.iter().map(|picture| picture.image.clone()).collect(),
    command,
    device: None,
  };
  if message.text.trim().is_empty() && message.images.is_empty() {
    return;
  }
  let stop = CancellationToken::new();
  let begins_no_turn = chat.goes_later();
  let (when, steer) = {
    let mut keeping = lock(&chat.keeping);
    if keeping.sending.is_some() {
      return;
    }
    keeping.sending = Some(OnItsWay {
      stop: stop.clone(),
      begins_no_turn,
      is_taken: false,
    });
    keeping.waits_on = None;
    (keeping.goes_at.take(), mem::take(&mut keeping.steer))
  };
  if typed_since(chat).sent().is_none() {
    begins(chat);
  }
  let thinking_since = (!begins_no_turn
    && !chat.is_at_work()
    && !matches!(message.command, Some(Command::Compact | Command::Script { .. })))
  .then(|| known.0.clock.now());
  if thinking_since.is_some() {
    stand(chat).change(|stand| stand.sending(thinking_since));
  }
  chat.sending.set(true);
  set(&chat.refused, None);
  let sending = Sending {
    known: Arc::downgrade(&known.0),
    chat: chat.clone(),
    editing,
    steer,
    when,
    begins_no_turn,
    thinking_since,
    page_before: Some(page).filter(|page| matches!(page, Place::NewChat { .. })),
    stop,
    has_stopped: false,
    begun: None,
  };
  known.spawn(sending.go(message, with));
}

/// For what needs a chat before anything is said in it. What is written stays in the box.
pub async fn begin_unsaid(chat: &OpenChat) -> Result<ChatId, Refusal> {
  let stop = CancellationToken::new();
  loop {
    until(&chat.sending, |sending| !*sending).await;
    if let Some(id) = chat.number.get_untracked() {
      return Ok(id);
    }
    let is_taken = {
      let sending = &mut lock(&chat.keeping).sending;
      let is_taken = sending.is_some();
      sending.get_or_insert_with(|| OnItsWay {
        stop: stop.clone(),
        begins_no_turn: true,
        is_taken: false,
      });
      is_taken
    };
    if !is_taken {
      break;
    }
    yield_now().await;
  }
  chat.sending.set(true);
  let known = || chat.known.upgrade().map(Known);
  let page = known().map(|known| known.0.places.now().get_untracked());
  let mut sending = Sending {
    known: chat.known.clone(),
    chat: chat.clone(),
    editing: None,
    steer: false,
    when: None,
    begins_no_turn: true,
    thinking_since: None,
    page_before: page.filter(|page| matches!(page, Place::NewChat { .. })),
    stop,
    has_stopped: false,
    begun: None,
  };
  let begun = sending.begin().await;
  if let Some(known) = known() {
    sending.shows_it(&known);
  }
  lock(&chat.keeping).sending = None;
  chat.sending.set(false);
  if let Some(known) = known() {
    show_again(&known);
    remembered::changed(&known);
  }
  begun.map_err(|no| no.map_or_else(not_there, No::refusal))
}

struct Sending {
  known: Weak<Inner>,
  chat: OpenChat,
  editing: Option<Arc<Editing>>,
  steer: bool,
  when: Option<When>,
  begins_no_turn: bool,
  thinking_since: Option<u64>,
  page_before: Option<Place>,
  stop: CancellationToken,
  has_stopped: bool,
  begun: Option<ChatId>,
}

/// `None` if the person took it back, or the window is gone.
type NotTaken = Option<No>;

fn is_no_longer_planned(no: Option<&No>) -> bool {
  matches!(no, Some(No::Refused(refusal)) if refusal.told.key == "later.gone")
}

impl Sending {
  fn known(&self) -> Result<Known, NotTaken> {
    self.known.upgrade().map(Known).ok_or(None)
  }

  async fn go(mut self, message: Message, with: With) {
    let command = message.command.clone();
    let said = self.say(message, with.clone().fixed()).await;
    if said.is_ok() {
      // Whoever stops it from here on stops the turn.
      if let Some(sending) = &mut lock(&self.chat.keeping).sending {
        sending.is_taken = true;
      }
      self.is_taken_out_of_the_box().await;
    }
    let Ok(known) = self.known() else {
      return;
    };
    let chat = self.chat.clone();
    let is_taken = said.is_ok();
    match said {
      Ok(()) => {
        forgets_copies(&chat);
        remembered::uses(&known, with);
        if let Some(Command::Skill { file, .. }) = command {
          remembered::uses_skill(&known, file);
        }
        self.shows_it(&known);
      }
      Err(no) => {
        typed_since(&chat).ends();
        stand(&chat).change(|stand| stand.sending(None));
        let was_refused = !matches!(no, Some(No::Unclear(_) | No::Lost(_)));
        if !was_refused || !self.takes_back(&known) {
          self.shows_it(&known);
        }
        if let Some(editing) = self.editing.as_ref().filter(|_| is_no_longer_planned(no.as_ref())) {
          goes_into_the_draft(&chat, editing);
          // It went at a time, and the second press of a double click would send it now.
          is_put(&known.0.clock, &chat);
        }
        set(&chat.refused, no.map(|no| no.refusal().into()));
      }
    }
    lock(&chat.keeping).sending = None;
    chat.sending.set(false);
    let is_answering = is_taken || chat.is_at_work();
    if is_answering && !self.begins_no_turn && self.stop.is_cancelled() && !self.has_stopped {
      super::stop(&chat);
    }
    show_again(&known);
    remembered::changed(&known);
  }

  async fn is_taken_out_of_the_box(&self) {
    let (chat, edited) = (self.chat.clone(), self.editing.is_some());
    let (is_out, out) = oneshot::channel();
    in_turn(&self.chat, move || {
      // Before the draft changes, for the height of the box follows from that.
      chat.taken.update(|taken| *taken += 1);
      leaves_the_box(&chat, edited);
      _ = is_out.send(());
    });
    _ = out.await;
  }

  fn shows_it(&self, known: &Known) {
    if let Some(id) = self.begun {
      list(known).change(|list| list.is_taken(id));
    }
  }

  async fn say(&mut self, message: Message, with: With) -> Result<(), NotTaken> {
    if self
      .known()?
      .settings()
      .get_untracked()
      .account(&with.account)
      .is_none()
    {
      return Err(Some(No::Refused(Refusal {
        kind: FailureKind::Other,
        told: told!("account.gone_take_another"),
      })));
    }
    let id = match self.chat.number.get_untracked() {
      Some(id) => id,
      None => self.begin().await?,
    };
    bring_back(&self.known, &self.chat, id).await?;
    if self.stop.is_cancelled() {
      return Err(None);
    }
    let edits = self.editing.as_ref().map(|editing| &editing.what);
    let left = match edits {
      Some(Edits::Waiting { row, .. }) if self.when.is_some() => Some(row.number),
      _ => None,
    };
    let ask = match (edits, self.when.take()) {
      (Some(Edits::Earlier { entry: of }), _) => Ask::SayInstead {
        thinking_since: self.thinking_since,
        chat: id,
        of: *of,
        message,
        with,
      },
      (Some(Edits::Planned { number, .. }), when) => Ask::ChangePlanned {
        chat: id,
        planned: *number,
        message,
        with,
        when,
      },
      (Some(Edits::Waiting { .. } | Edits::Sent { .. }) | None, Some(when)) => Ask::Plan {
        chat: id,
        message,
        with,
        when,
      },
      (Some(Edits::Waiting { .. } | Edits::Sent { .. }) | None, None) if self.steer => Ask::Steer {
        thinking_since: self.thinking_since,
        chat: id,
        message,
        with,
        place: match edits {
          Some(Edits::Waiting { row, .. }) => Some(row.number),
          _ => None,
        },
      },
      (Some(Edits::Waiting { row, .. }), None) => Ask::Say {
        thinking_since: self.thinking_since,
        chat: id,
        message,
        with,
        place: Some(row.number),
      },
      (Some(Edits::Sent { .. }) | None, None) => Ask::Say {
        thinking_since: self.thinking_since,
        chat: id,
        message,
        with,
        place: None,
      },
    };
    let mut said = pin!(asking(&self.known()?, ask));
    let answer = tokio::select! {
      biased;
      answer = &mut said => answer,
      // An agent that works here has nothing to do with a message that goes later.
      () = self.stop.cancelled(), if !self.begins_no_turn => {
        self.has_stopped = true;
        let stopped = asking(&self.known()?, Ask::Stop(id));
        join(said, stopped).await.0
      }
    };
    match answer {
      Ok(_) => {
        left.iter().for_each(|waiting| self.chat.let_go(*waiting));
        Ok(())
      }
      Err(No::Refused(_)) if self.has_stopped => Err(None),
      Err(no) => Err(Some(no)),
    }
  }

  async fn begin(&mut self) -> Result<ChatId, NotTaken> {
    let chat = self.chat.clone();
    let mode = chat.chosen_mode.get_untracked();
    let servers = chat.chosen_servers.get_untracked();
    let project = chat.project.get_untracked().unwrap_or_default();
    let (another, begun) = {
      let known = self.known()?;
      list(&known).change(|list| list.begin());
      let another = another(&known);
      let (project, servers) = (project.clone(), servers.clone());
      let begin = match chat.begins_in_worktree(&known) {
        // Where the project is at when the first message makes it.
        true => Ask::BeginInWorktree {
          project,
          mode,
          from: None,
          servers,
        },
        false => Ask::Begin { project, mode, servers },
      };
      (another, asking(&known, begin))
    };
    let begun = begun.await.map(|reply| match reply {
      Reply::Begun(id) => id,
      other => unreachable!("the runner answers what it is asked and not {other:?}"),
    });
    let known = self.known()?;
    let id = match begun {
      Ok(id) => id,
      Err(no) => {
        match no {
          No::Lost(_) => delete_the_lost(&known, project, another),
          No::Refused(_) | No::Unclear(_) => delete(&known, list(&known).change(List::begins_no_more)),
        }
        return Err(Some(no));
      }
    };
    delete(&known, list(&known).change(|list| list.has_begun(id, &chat)));
    self.begun = Some(id);
    chat.number.set(Some(id));
    // First the page and then the next new chat: in between, the page would show that one.
    let from = self.page_before.clone().unwrap_or(Place::NewChat { project: None });
    known.0.places.becomes(&from, &Place::Chat(id));
    list(&known).change(|list| list.begins_another(&known));
    show_again(&known);
    let chosen = chat.chosen_mode.get_untracked().filter(|chosen| Some(*chosen) != mode);
    let switched = chat.chosen_servers.get_untracked().into_iter();
    let switched = switched.filter(|(server, on)| servers.get(server) != Some(on));
    let mode = chosen.map(|mode| Ask::Mode { chat: id, mode });
    let switched = switched.map(|(server, on)| Ask::SwitchServer { chat: id, server, on });
    let changes: Vec<_> = mode
      .into_iter()
      .chain(switched)
      .map(|ask| asking(&known, ask))
      .collect();
    drop(known);
    for changed in changes {
      changed.await.map_err(Some)?;
    }
    Ok(id)
  }

  fn takes_back(&self, known: &Known) -> bool {
    self.begun.is_some_and(|id| is_new_again(known, &self.chat, id))
  }
}

/// `false` if there is another new chat meanwhile in which somebody has written: then this one stays as it has begun.
pub fn is_new_again(known: &Known, chat: &OpenChat, id: ChatId) -> bool {
  if !list(known).change(|list| list.take_back(chat)) {
    return false;
  }
  let project = chat.project.get_untracked();
  let begins_with = {
    let settings = known.0.settings.get_untracked();
    settings.beginning(project.as_deref().unwrap_or_default()).mode
  };
  let listed = chat.listed.get_untracked();
  // It could be changed while the chat had begun.
  let mode = listed.as_ref().map(|listed| listed.chat.mode);
  if let Some(mode) = mode
    && mode != chat.chosen_mode.get_untracked().unwrap_or(begins_with)
  {
    chat.chosen_mode.set(Some(mode));
  }
  if let Some(listed) = &listed {
    set(&chat.chosen_servers, listed.chat.servers.clone());
    set(&chat.in_worktree, Some(listed.chat.worktree.is_some()));
  }
  known.0.places.becomes(&Place::Chat(id), &Place::NewChat { project });
  chat.number.set(None);
  list(known).change(|list| list.is_new_again(id));
  stand(chat).change(Stand::begin_anew);
  delete(known, [id]);
  true
}

/// The runner may have begun it before it went. Only the next one says so, and nothing tells it apart but that it is empty.
fn delete_the_lost(known: &Known, project: String, another: BoxFuture<'static, ()>) {
  let window = Arc::downgrade(&known.0);
  // A closing window does not wait for this: there may never be another runner.
  known.0.runtime.spawn(async move {
    another.await;
    if let Some(known) = window.upgrade().map(Known) {
      delete(&known, list(&known).change(|list| list.was_lost(project)));
      remembered::changed(&known);
    }
  });
}

/// No agent works where nobody sees it.
pub(super) async fn bring_back(known: &Weak<Inner>, chat: &OpenChat, id: ChatId) -> Result<(), NotTaken> {
  let is_away = chat
    .listed
    .with_untracked(|listed| listed.as_ref().is_some_and(|listed| listed.chat.put_away));
  if is_away {
    let back = {
      let known = known.upgrade().map(Known).ok_or(None)?;
      asking(&known, Ask::PutAway { chat: id, away: false })
    };
    back.await.map_err(Some)?;
  }
  Ok(())
}

pub fn stop(chat: &OpenChat) {
  let works = chat.is_at_work();
  {
    let keeping = lock(&chat.keeping);
    if let Some(sending) = &keeping.sending
      && !sending.is_taken
      && !(works && sending.begins_no_turn)
    {
      sending.stop.cancel();
      drop(keeping);
      stand(chat).change(|stand| stand.sending(None));
      return;
    }
  }
  let (Some(known), Some(id)) = (chat.known.upgrade().map(Known), chat.number.get_untracked()) else {
    return;
  };
  let (stopped, chat) = (asking(&known, Ask::Stop(id)), chat.clone());
  known.spawn(async move {
    if let Err(no) = stopped.await {
      chat.refused.set(Some(no.refusal().into()));
    }
  });
}

pub fn try_again(chat: &OpenChat) {
  let (Some(known), Some(id), Some(with)) = (
    chat.known.upgrade().map(Known),
    chat.number.get_untracked(),
    chat.sends_with(),
  ) else {
    return;
  };
  if mem::replace(&mut lock(&chat.keeping).is_tried_again, true) {
    return;
  }
  set(&chat.refused, None);
  let (window, chat) = (Arc::downgrade(&known.0), chat.clone());
  known.spawn(async move {
    let tried = async {
      bring_back(&window, &chat, id).await?;
      let known = window.upgrade().map(Known).ok_or(None)?;
      let tried = asking(
        &known,
        Ask::TryAgain {
          chat: id,
          with: with.clone().fixed(),
        },
      );
      drop(known);
      tried.await.map_err(Some)
    };
    let tried = tried.await;
    lock(&chat.keeping).is_tried_again = false;
    match (tried, window.upgrade().map(Known)) {
      (Ok(_), Some(known)) => remembered::uses(&known, with),
      (Err(Some(no)), _) => chat.refused.set(Some(no.refusal().into())),
      _ => {}
    }
  });
}
