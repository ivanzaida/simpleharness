use std::collections::{BTreeSet, HashMap};
use std::io::Cursor;
use std::sync::{Arc, Mutex, PoisonError};

use image::ImageReader;
use lurq::core::Signal;
use simpleharness_link::chat::{ChatId, Picture};
use simpleharness_link::phone::{Answer, Ask, Asked, Chat, Message, Now, Reply, Stands, Talked, Transcript, With};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::Image;
use simpleharness_ui::signals::set;

use crate::computer::{Computer, Models};
use crate::phone::Phone;

/// A chat that was opened. What is written in it stays until the app ends.
pub struct Live {
  pub id: ChatId,
  /// `None` if it was deleted, or is not known yet.
  pub chat: Signal<Option<Arc<Chat>>>,
  pub talk: Signal<Arc<Transcript>>,
  pub stands: Signal<Arc<Stands>>,
  pub has_come: Signal<bool>,
  /// Why it can't be shown any more.
  pub lost: Signal<Option<String>>,
  /// `None` as long as the person leaves it as it is.
  pub choice: Signal<Option<With>>,
  /// Why the last thing that was asked for did not come about.
  pub trouble: Signal<Option<Told>>,
  /// A message is on its way.
  pub sends: Signal<bool>,
  /// Those whose answer is on its way or has arrived.
  pub answered: Signal<BTreeSet<u64>>,
  pub draft: Draft,
  shots: Mutex<HashMap<String, Signal<Shown>>>,
}

#[derive(Clone)]
pub struct Draft {
  pub text: Signal<String>,
  pub pictures: Signal<Vec<Shot>>,
  pub changes: Signal<Option<Changes>>,
  /// A picture that was chosen could not be read.
  pub has_unread: Signal<bool>,
}

impl Default for Draft {
  fn default() -> Self {
    Self {
      text: Signal::new(String::new()),
      pictures: Signal::new(Vec::new()),
      changes: Signal::new(None),
      has_unread: Signal::new(false),
    }
  }
}

impl Draft {
  pub fn clears(&self) {
    set(&self.text, String::new());
    set(&self.pictures, Vec::new());
    set(&self.changes, None);
    set(&self.has_unread, false);
  }

  /// `None` if nothing is written.
  pub fn message(&self) -> Option<Message> {
    let text = self.text.with_untracked(|text| text.trim().to_owned());
    let pictures = self
      .pictures
      .with_untracked(|pictures| pictures.iter().map(|shot| shot.image.clone()).collect());
    let message = Message { text, pictures };
    (message != Message::default()).then_some(message)
  }
}

/// Which message the draft takes the place of, by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changes {
  Waiting(u64),
  /// All after it goes.
  Read(u64),
}

#[derive(Clone, Debug)]
pub struct Shot {
  pub image: Image,
  pub wide: f32,
  pub high: f32,
}

impl PartialEq for Shot {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.image.bytes, &other.image.bytes)
  }
}

impl Shot {
  /// `None` if it is no picture.
  pub fn of(image: Image) -> Option<Self> {
    let reader = ImageReader::new(Cursor::new(&*image.bytes))
      .with_guessed_format()
      .ok()?;
    let (wide, high) = reader.into_dimensions().ok()?;
    (wide > 0 && high > 0).then_some(Self {
      image,
      wide: wide as f32,
      high: high as f32,
    })
  }
}

/// A picture of the talk.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
  Loading,
  There(Shot),
  Gone,
}

pub fn works(now: Now) -> bool {
  now == Now::AtWork || needs_the_person(now)
}

pub fn needs_the_person(now: Now) -> bool {
  matches!(
    now,
    Now::WantsCommand | Now::WantsChange | Now::Wants | Now::HasQuestion | Now::HasPlan
  )
}

impl Live {
  pub fn new(id: ChatId, chat: Option<Arc<Chat>>) -> Self {
    Self {
      id,
      chat: Signal::new(chat),
      talk: Signal::new(Arc::default()),
      stands: Signal::new(Arc::default()),
      has_come: Signal::new(false),
      lost: Signal::new(None),
      choice: Signal::new(None),
      trouble: Signal::new(None),
      sends: Signal::new(false),
      answered: Signal::new(BTreeSet::new()),
      draft: Draft::default(),
      shots: Mutex::default(),
    }
  }

  pub fn now(&self) -> Now {
    self
      .chat
      .with(|chat| chat.as_ref().map(|chat| chat.now).unwrap_or_default())
  }

  pub(crate) fn is_now(&self, chat: Option<Arc<Chat>>) {
    set(&self.chat, chat);
  }

  pub(crate) fn looks_again(&self) {
    set(&self.lost, None);
  }

  pub(crate) fn hears(&self, talked: Talked) {
    let mut talk = self.talk.get_untracked();
    Arc::make_mut(&mut talk).takes(talked);
    self.talk.set(talk);
    set(&self.has_come, true);
  }

  pub(crate) fn stands_so(&self, stands: Stands) {
    let is_asked = |question: &u64| stands.asks.iter().any(|asked| asked.question == *question);
    if self.answered.with_untracked(|answered| !answered.iter().all(is_asked)) {
      self.answered.update(|answered| answered.retain(is_asked));
    }
    let changed = self.draft.changes.get_untracked();
    if let Some(Changes::Waiting(number)) = changed
      && !stands.waiting.iter().any(|waiting| waiting.number == number)
    {
      // What was written stays, as a message of its own.
      self.draft.changes.set(None);
    }
    set(&self.stands, Arc::new(stands));
  }

  /// Whoever answers next.
  pub fn with(&self) -> Option<With> {
    self
      .choice
      .get()
      .or_else(|| self.stands.with(|stands| stands.with.clone()))
  }

  /// Those that nobody has answered yet.
  pub fn all_asks(&self) -> Vec<Asked> {
    let answered = self.answered.get();
    let is_open = |asked: &&Asked| !answered.contains(&asked.question);
    self
      .stands
      .with(|stands| stands.asks.iter().filter(is_open).cloned().collect())
  }

  pub fn asks(&self) -> Option<Asked> {
    self.all_asks().into_iter().next()
  }
}

/// A chat of one of the computers, as its screen has it.
#[derive(Clone)]
pub struct Here {
  pub phone: Phone,
  pub computer: Computer,
  pub live: Arc<Live>,
}

impl PartialEq for Here {
  fn eq(&self, other: &Self) -> bool {
    self.phone == other.phone && Arc::ptr_eq(&self.live, &other.live)
  }
}

impl Here {
  /// What came of it is seen in the news. If it was refused, that is `trouble`.
  pub fn does(&self, ask: Ask) {
    self.does_then(ask, |_| {});
  }

  /// `then` is told whether it was done.
  pub fn does_then(&self, ask: Ask, then: impl FnOnce(bool) + Send + 'static) {
    let trouble = self.live.trouble.clone();
    set(&trouble, None);
    self.asks_then(ask, move |asked| {
      let is_done = asked.is_ok();
      if let Err(why) = asked {
        trouble.set(Some(why));
      }
      then(is_done);
    });
  }

  /// For whoever says themselves why it was refused.
  pub fn asks_then(&self, ask: Ask, then: impl FnOnce(Result<Reply, Told>) + Send + 'static) {
    let computer = self.computer.clone();
    self.computer.around.spawn(async move { then(computer.ask(ask).await) });
  }

  /// Whether the person still looks at it.
  pub fn is_open(&self) -> bool {
    self.computer.has_open(self.live.id)
  }

  /// Does nothing if nothing is written. What is written goes away only once the computer has it.
  pub fn sends(&self) {
    let (live, chat) = (&self.live, self.live.id);
    let (Some(message), Some(with)) = (live.draft.message(), live.with_untracked()) else {
      return;
    };
    if live.sends.get_untracked() {
      return;
    }
    live.sends.set(true);
    let changes = live.draft.changes.get_untracked();
    let sent = message.clone();
    let ask = match changes {
      Some(Changes::Waiting(waiting)) => Ask::Change { chat, waiting, message },
      Some(Changes::Read(of)) => Ask::SayInstead {
        chat,
        of,
        message,
        with,
      },
      None => Ask::Say { chat, message, with },
    };
    let own = live.clone();
    self.does_then(ask, move |is_done| {
      // More may have been written meanwhile.
      if is_done && own.draft.message().as_ref() == Some(&sent) {
        own.draft.clears();
      }
      own.sends.set(false);
    });
  }

  pub fn stops(&self) {
    self.does(Ask::Stop { chat: self.live.id });
  }

  pub fn goes_on(&self, with: Option<With>) {
    let Some(with) = with.or_else(|| self.live.with_untracked()) else {
      return;
    };
    set(&self.live.choice, Some(with.clone()));
    self.does(Ask::TryAgain {
      chat: self.live.id,
      with,
    });
  }

  /// The next question can be shown at once. If the answer was refused, this one is asked again.
  pub fn answers(&self, question: u64, answer: Answer) {
    let live = self.live.clone();
    live.answered.update(|answered| {
      answered.insert(question);
    });
    let ask = Ask::Answer {
      chat: live.id,
      question,
      answer,
    };
    self.does_then(ask, move |is_done| {
      if !is_done {
        live.answered.update(|answered| {
          answered.remove(&question);
        });
      }
    });
  }

  pub fn begins_to_change_what_was_read(&self, number: u64, text: &str, pictures: Vec<Shot>) {
    let draft = &self.live.draft;
    set(&draft.text, text.to_owned());
    set(&draft.pictures, pictures);
    set(&draft.changes, Some(Changes::Read(number)));
  }

  /// Only its beginning is known until the computer is asked for the rest.
  pub fn begins_to_change_what_waits(&self, waiting: u64) {
    let own = self.clone();
    let ask = Ask::Whole {
      chat: self.live.id,
      waiting,
    };
    set(&own.live.trouble, None);
    self.computer.around.spawn(async move {
      let (live, asked) = (&own.live, own.computer.ask(ask).await);
      match asked {
        Ok(Reply::Whole { message: Some(message) }) => {
          let pictures = message.pictures.into_iter().filter_map(Shot::of).collect();
          set(&live.draft.text, message.text);
          set(&live.draft.pictures, pictures);
          set(&live.draft.changes, Some(Changes::Waiting(waiting)));
        }
        Ok(_) => live.trouble.set(Some(told!("phone.no_message"))),
        Err(why) => live.trouble.set(Some(why)),
      }
    });
  }

  /// Is asked for once, and again if it could not be brought.
  pub fn picture(&self, of: &Picture) -> Signal<Shown> {
    let mut shots = self.live.shots.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(shot) = shots.get(&of.name) {
      return shot.clone();
    }
    let shot = Signal::new(Shown::Loading);
    shots.insert(of.name.clone(), shot.clone());
    let (own, name, shown) = (self.clone(), of.name.clone(), shot.clone());
    self.computer.around.spawn(async move {
      let ask = Ask::Picture {
        chat: own.live.id,
        name: name.clone(),
      };
      let asked = own.computer.ask(ask).await;
      shown.set(match asked {
        Ok(Reply::Picture { image: Some(image) }) => Shot::of(image).map_or(Shown::Gone, Shown::There),
        Ok(_) => Shown::Gone,
        Err(_) => {
          own
            .live
            .shots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&name);
          Shown::Gone
        }
      });
    });
    shot
  }

  /// As the computer names it, or as it is written if that was never said.
  pub fn model_name(&self, with: &With) -> Option<String> {
    model_name(&self.computer, with)
  }
}

pub fn model_name(computer: &Computer, with: &With) -> Option<String> {
  let model = with.model.as_ref()?;
  let named = computer.models.with(|models| match models.get(&with.account) {
    Some(Models::There(all)) => all.iter().find(|of| of.id == *model).map(|of| of.name.clone()),
    _ => None,
  });
  Some(named.unwrap_or_else(|| model.clone()))
}

impl Live {
  fn with_untracked(&self) -> Option<With> {
    let chosen = self.choice.get_untracked();
    chosen.or_else(|| self.stands.with_untracked(|stands| stands.with.clone()))
  }
}
