use std::mem::take;
use std::path::Path;
use std::sync::{Arc, Weak};

use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Listed, Now, Reply};
use simpleharness_link::mail::{AskedToGoOn, HeldFile, Mail, Party, SuggestedChat};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;

use super::kit::Kit;
use super::refusal::{of_chat, refused};
use super::waking::with;
use super::{Parts, Room};
use crate::conversation::{
  Between, Chat, ChatError, Gate, LastOf, MOST_WITHOUT_A_WORD, Taken, ToHold, cover_or_why, main_agent, since_1970,
};
use crate::helpers::models::agent_name;
use crate::helpers::words::{local_time, why_not};
use crate::tools::approval::{Grant, Need};
use crate::tools::chat_history::ChatHistory;
use crate::tools::chats::Others;
use crate::tools::door::{Asks, Yes};
use crate::tools::path::Together;
use crate::tools::tool::{Answer, Work};
use crate::work::rooms::Rooms;

const MOST_LISTED: usize = 50;
const MOST_ASKED: usize = 200;

const CLOSED: &str = "This conversation is closed.";
const STOPPED: &str = "It was not sent. The two chats have written many messages to each other without the user, who does not want that to \
                       go on now. Once they write to you, you can write there again. Go on without it, or end your turn.";
const NOBODY: &str =
  "It was not sent: the user was asked whether the two chats may go on writing to each other, and has not answered.";

#[derive(Clone)]
pub struct OfRoom {
  parts: Arc<Parts>,
  chat: Weak<Chat>,
  id: ChatId,
  project: String,
  history: Arc<ChatHistory>,
}

/// Takes the message out of the count again if it is not sent after all, also when its call is given up.
struct Counted {
  between: Arc<Between>,
  from: ChatId,
  to: ChatId,
  is_answer: bool,
  is_sent: bool,
}

impl Drop for Counted {
  fn drop(&mut self) {
    if !self.is_sent {
      if self.is_answer {
        self.between.may_still_answer(self.from, self.to);
      }
      let (between, from, to) = (self.between.clone(), self.from, self.to);
      tokio::spawn(async move {
        if let Err(error) = between.was_not_sent(from, to).await {
          tracing::warn!(%error, "a message that was not sent counts");
        }
      });
    }
  }
}

fn may_do_more(there: Mode, than: Mode) -> bool {
  let rank = |mode| match mode {
    Mode::Read => 0,
    Mode::Write => 1,
    Mode::Autopilot => 2,
  };
  rank(there) > rank(than)
}

fn in_words(why: &ChatError) -> String {
  why.told().whole().sentence
}

fn party(chat: &Listed, agent: String) -> Party {
  Party::Chat {
    chat: chat.id,
    title: chat.title.clone(),
    agent,
  }
}

fn held_by(title: &str, file: &HeldFile) -> String {
  format!(
    "{title} has held this file since {}: \u{201c}{}\u{201d}\n\nThat is chat {}, and the file is `{}`. Nothing was done. Do not change \
     it in another way; go on with something else, or end your turn. You are told as soon as it is free. If it cannot wait, write to \
     that chat with `send_message`.",
    local_time(file.since).unwrap_or_default(),
    file.why,
    file.chat,
    file.path
  )
}

impl OfRoom {
  pub fn new(parts: Arc<Parts>, chat: &Arc<Chat>, kit: &Kit) -> Self {
    let others = Self {
      parts,
      chat: Arc::downgrade(chat),
      id: chat.id(),
      project: kit.project.clone(),
      history: kit.chat_history.clone(),
    };
    let holds = others.clone();
    kit.desk.refuses_what_is_held(move |file| holds.refuses(file));
    others
  }

  /// Only for a thread that may block.
  fn refuses(&self, file: &Path) -> Option<String> {
    let held = self.between().refuses(self.id, file)?;
    Some(Handle::current().block_on(self.held_by(&held)))
  }

  async fn held_by(&self, file: &HeldFile) -> String {
    let title = self.parts.chats.listed(file.chat).await.map(|chat| chat.title);
    let title = title.ok().filter(|title| !title.is_empty());
    let cover = cover_or_why(self.history.cover().await);
    let title = title.map_or_else(|| "Another chat".into(), |title| cover(title));
    let file = HeldFile {
      why: cover(file.why.clone()),
      path: cover(file.path.clone()),
      ..file.clone()
    };
    held_by(&title, &file)
  }

  fn between(&self) -> &Arc<Between> {
    self.parts.chats.between()
  }

  fn rooms(&self) -> Result<Arc<Rooms>, String> {
    self.parts.rooms.get().and_then(Weak::upgrade).ok_or(CLOSED.into())
  }

  async fn own(&self) -> Result<Listed, String> {
    self.parts.chats.listed(self.id).await.map_err(|why| in_words(&why))
  }

  async fn other(&self, to: ChatId) -> Result<Listed, String> {
    if to == self.id {
      return Err("That is this chat. Take the number of another one from `list_chats`.".into());
    }
    match self.parts.chats.listed(to).await {
      Ok(there) if there.project != self.project => Err(ChatError::Gone),
      there => there,
    }
    .map_err(|_| format!("This project has no chat {to}. `list_chats` says which there are."))
    .and_then(|there| match there.put_away {
      true => Err(format!("Chat {to} is archived, so nobody there can be written to.")),
      false => Ok(there),
    })
  }

  async fn list(self) -> Result<Answer, String> {
    let (chats, cover) = (&self.parts.chats, self.history.cover().await?);
    let mut all = chats.list(&self.project).await.map_err(|why| in_words(&why))?;
    all.retain(|chat| !chat.put_away);
    let more = all.len().saturating_sub(MOST_LISTED);
    all.truncate(MOST_LISTED);
    for chat in &mut all {
      chat.title = cover(take(&mut chat.title));
    }
    let ids = all.iter().map(|chat| chat.id).collect();
    let mut last = chats.last_of(ids, cover.clone()).await.map_err(|why| in_words(&why))?;
    let held = self.between().held().borrow().clone();
    let lines = all.iter().map(|chat| {
      let last = last.remove(&chat.id).unwrap_or_default();
      self.line(chat, last, held.iter().filter(|file| file.chat == chat.id))
    });
    let mut text = lines.collect::<Vec<_>>().join("\n");
    if more > 0 {
      text += &format!("\n{more} older ones are left out.");
    }
    Ok(cover(text).into())
  }

  fn line<'a>(&self, chat: &Listed, last: LastOf, held: impl Iterator<Item = &'a HeldFile>) -> String {
    let mut line = format!("chat {}, {:?}", chat.id, chat.title);
    if chat.id == self.id {
      line += ", is this one";
    }
    if let Some(by) = last.by {
      line += &format!(". {}", agent_name(&by.agent, None));
      line += match chat.now {
        Now::Working => " works",
        Now::Waiting => " waits for the user",
        Now::Idle => " does nothing now",
      };
    } else {
      line += ". Nobody has worked there yet";
    }
    if let Some(asked) = last.asked {
      let asked: String = asked.split_whitespace().collect::<Vec<_>>().join(" ");
      let short: String = asked.chars().take(MOST_ASKED).collect();
      let cut = if short.len() < asked.len() { " ..." } else { "" };
      line += &format!(". Was last asked: {short:?}{cut}");
    }
    let held: Vec<_> = held.map(|file| format!("`{}`", file.path)).collect();
    if !held.is_empty() {
      line += &format!(". Holds {}", held.join(", "));
    }
    line
  }

  async fn write(self, to: ChatId, text: String, call: String, asks: Asks) -> Result<Answer, String> {
    let (between, rooms) = (self.between().clone(), self.rooms()?);
    self.other(to).await?;
    loop {
      match between.may_write(self.id, to).await.map_err(|why| in_words(&why))? {
        Gate::Open => break,
        Gate::Stopped => return Err(STOPPED.into()),
        Gate::Enough => self.asks_to_go_on(to, &asks).await?,
      }
    }
    let mut counted = Counted {
      between: between.clone(),
      from: self.id,
      to,
      is_answer: false,
      is_sent: false,
    };
    let with_its_answer = self.is_allowed(&mut counted, &text, &asks).await?;
    let (own, there) = (self.own().await?, self.other(to).await?);
    let here = self.chat.upgrade().ok_or(CLOSED)?;
    let writer = here.last_agent().await.map_err(|why| in_words(&why))?;
    let mail = Mail {
      from: party(&own, writer.map(|by| by.agent).unwrap_or_default()),
      to: Party::Agent(String::new()),
      written_by: call,
      at: since_1970(),
      text,
      waits: false,
      is_task: false,
      entry: None,
      unread: None,
    };
    let mut taken = None;
    let receives = async |room: &Room, given_up: &CancellationToken| {
      taken = Some(room.receives(mail, given_up).await?);
      Ok(())
    };
    let sent = rooms.begin(to, receives).await;
    sent.map_err(|why| why_not(why.told))?;
    counted.is_sent = true;
    between.wrote(self.id, to, with_its_answer);
    let then = match taken {
      Some(Taken::UntilAWord) => {
        "It waits there until the user writes to that chat, for they have stopped it, or it has worked for long without them. So do \
         not count on an answer."
      }
      Some(Taken::AfterStep) => "Its agent is at work and gets it before its next step.",
      _ => "Its agent begins with it now.",
    };
    let answer = "If it answers, that comes to you as a message by itself, so do not wait for it.";
    let title = cover_or_why(self.history.cover().await)(there.title);
    Ok(format!("Sent to chat {to}, {title:?}. {then} {answer}").into())
  }

  async fn is_allowed(&self, counted: &mut Counted, text: &str, asks: &Asks) -> Result<bool, String> {
    let (between, to) = (self.between(), counted.to);
    let more = async || {
      let (own, there) = (self.own().await?, self.other(to).await?);
      let more = may_do_more(there.mode, own.mode).then_some(there.mode);
      Ok::<_, String>((more, there.title))
    };
    loop {
      let (may_do_more, title) = more().await?;
      counted.is_answer = between.takes_its_answer(self.id, to);
      if counted.is_answer || may_do_more.is_none() && between.is_all_allowed(self.id, to) {
        return Ok(false);
      }
      let need = Need::Message {
        to,
        title,
        text: text.into(),
        may_do_more,
      };
      let yes = asks.permission(need).await.map_err(|no| no.to_string())?;
      let (now, _) = more().await?;
      if now.is_some() && now != may_do_more {
        // The yes was not about a chat that may do so much.
        continue;
      }
      let Yes::OfThePerson(grant) = yes else {
        return Ok(false);
      };
      let noted = between.has_been_allowed(self.id, to).await;
      noted.map_err(|why| in_words(&why))?;
      if grant == Some(Grant::AllBetween) {
        between.allows_all(self.id, to);
      }
      return Ok(grant == Some(Grant::WithItsAnswer));
    }
  }

  async fn asks_to_go_on(&self, to: ChatId, asks: &Asks) -> Result<(), String> {
    let (own, there) = (self.own().await?, self.other(to).await?);
    let here = self.chat.upgrade().ok_or(CLOSED)?;
    let other = self.parts.chats.chat(to).await.map_err(|why| in_words(&why))?;
    let its_agent = other.last_agent().await.map_err(|why| in_words(&why))?;
    let its_agent = main_agent(&its_agent.map(|by| by.agent).unwrap_or_default());
    let about = |chat: Listed, is_asked_here| AskedToGoOn {
      with: chat.id,
      title: chat.title,
      messages: MOST_WITHOUT_A_WORD,
      is_asked_here,
    };
    let (questions, its_questions) = (here.questions(), other.questions());
    let answer = tokio::select! {
      answer = questions.may_go_on(asks.who(), about(there, true)) => answer,
      answer = its_questions.may_go_on(&its_agent, about(own, false)) => answer,
      may_write = self.between().is_decided(self.id, to) => {
        return may_write.then_some(()).ok_or_else(|| STOPPED.into());
      }
    };
    let yes = answer.ok_or(NOBODY)?;
    let noted = self.between().go_on(self.id, to, yes).await;
    noted.map_err(|why| in_words(&why))?;
    match yes {
      true => Ok(()),
      false => Err(STOPPED.into()),
    }
  }

  async fn start(self, name: String, brief: String, asks: Asks) -> Result<Answer, String> {
    let chat = self.chat.upgrade().ok_or(CLOSED)?;
    let suggested = SuggestedChat {
      by: chat.at_work().ok_or(CLOSED)?,
      mode: self.own().await?.mode,
      name,
      brief,
    };
    let begun = chat.questions().suggest(asks.who(), suggested).await.ok_or(
      "The user does not want this chat now, so there is none. Do not suggest it again unless they ask for it. Go on with your own task.",
    )?;
    Ok(
      format!(
        "The user has started it: chat {begun}. Its agent has your brief and works beside you. `send_message` with `chat` {begun} \
         writes to it."
      )
      .into(),
    )
  }

  async fn hold(self, files: Vec<ToHold>, why: String) -> Result<Answer, String> {
    let names: Vec<_> = files.iter().map(|file| format!("`{}`", file.path)).collect();
    let why = self.history.cover().await?(why);
    let held = self.between().hold(self.id, &self.project, files, &why).await;
    match held.map_err(|why| in_words(&why))? {
      Ok(()) => Ok(
        format!(
          "This chat holds {} now. Release what you no longer need.",
          names.join(", ")
        )
        .into(),
      ),
      Err(file) => Err(self.held_by(&file).await),
    }
  }

  async fn release(self, files: Vec<ToHold>) -> Result<Answer, String> {
    let places: Vec<_> = files.iter().map(|file| Together::capital(&file.place)).collect();
    let is_it = |place: &Path, file: &HeldFile| file.chat == self.id && places.iter().any(|its| its == place);
    let released = self.between().release(is_it).await.map_err(|why| in_words(&why))?;
    if released.is_empty() {
      return Err("This chat holds none of them.".into());
    }
    self.rooms()?.are_free(&released).await;
    let names: Vec<_> = released.iter().map(|file| format!("`{}`", file.path)).collect();
    Ok(format!("Released {}. Every chat may change them again.", names.join(", ")).into())
  }
}

impl Others for OfRoom {
  fn list(&self) -> Work {
    Box::pin(self.clone().list())
  }

  fn write(&self, to: ChatId, text: String, call: String, asks: Asks) -> Work {
    Box::pin(self.clone().write(to, text, call, asks))
  }

  fn start(&self, name: String, brief: String, asks: Asks) -> Work {
    Box::pin(self.clone().start(name, brief, asks))
  }

  fn hold(&self, files: Vec<ToHold>, why: String) -> Work {
    Box::pin(self.clone().hold(files, why))
  }

  fn release(&self, files: Vec<ToHold>) -> Work {
    Box::pin(self.clone().release(files))
  }
}

impl Room {
  /// Refused if nobody works here and nobody can begin. Then nothing of it stays.
  async fn receives(&self, mail: Mail, given_up: &CancellationToken) -> Result<Taken, Refusal> {
    let mut _one_at_a_time = None;
    let by = match self.chat.at_work() {
      Some(by) => by,
      None => {
        _one_at_a_time = Some(self.beginning.lock().await);
        let last = self.chat.last_agent().await.map_err(of_chat)?;
        let by = last.ok_or_else(|| refused(told!("mail.nobody_yet")))?;
        if self.chat.at_work().is_none() {
          let ready = async {
            self.ready(&with(&by), given_up).await?;
            self.has_room_for(&by)
          };
          let ready = given_up.run_until_cancelled(ready).await;
          ready.unwrap_or_else(|| Err(refused(told!("mail.stopped"))))?;
        }
        by
      }
    };
    let mail = Mail {
      to: Party::Agent(by.agent.clone()),
      ..mail
    };
    self.chat.hears_of(by, mail.clone().into()).await;
    Ok(self.chat.has_taken(&mail))
  }

  /// The new chat has its brief before the one that has suggested it goes on.
  pub(super) async fn begins_suggested(&self, question: u64) -> Result<(), Refusal> {
    let me = self.me.upgrade().ok_or_else(|| of_chat(ChatError::Gone))?;
    // On a task of its own, for a window that goes meanwhile would leave half a chat.
    let begins = tokio::spawn(async move { me.begins(question).await });
    begins.await.unwrap_or_else(|_| Err(super::refusal::fault()))
  }

  async fn begins(&self, question: u64) -> Result<(), Refusal> {
    let parts = self.kit.parts();
    let answered = || of_chat(ChatError::Answered);
    let suggested = self.chat.suggested(question).ok_or_else(answered)?;
    let own = parts.chats.listed(self.chat.id()).await.map_err(of_chat)?;
    let writer = self.chat.last_agent().await.map_err(of_chat)?;
    let rooms = parts.rooms.get().and_then(Weak::upgrade).ok_or_else(answered)?;
    let worktree = match own.worktree {
      Some(_) => Some(parts.worktrees.wanted(&own.project, None).await?),
      None => None,
    };
    let begun = parts
      .chats
      .begin_in(&own.project, suggested.mode, worktree, own.servers.clone())
      .await;
    let new = begun.map_err(of_chat)?.id();
    let ready = async {
      parts.tell_servers().await?;
      parts.chats.rename(new, &suggested.name).await
    };
    let answer = ready
      .await
      .and_then(|()| self.chat.answer(question, Reply::NewChat(Some(new))));
    if let Err(why) = answer {
      parts.chats.delete(new).await.map_err(of_chat)?;
      return Err(of_chat(why));
    }
    let mail = Mail {
      from: party(&own, writer.map(|by| by.agent).unwrap_or_default()),
      to: Party::Agent(suggested.by.agent.clone()),
      written_by: format!("suggested {question}"),
      at: since_1970(),
      text: suggested.brief,
      waits: false,
      is_task: true,
      entry: None,
      unread: None,
    };
    rooms.tells_by(new, Some(suggested.by), mail.into()).await
  }
}
