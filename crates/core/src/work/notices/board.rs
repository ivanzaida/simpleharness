//! What is told to the person and when. It knows nothing of Windows, and only what is on its board.

use std::collections::{BTreeMap, HashMap};
use std::mem;

use simpleharness_link::chat::{ChatId, Now, Question, What};
use simpleharness_link::question::Who;
use simpleharness_link::settings::Notify;
use simpleharness_link::turn::{Ended, Failure, Step};

use super::said::Said;
use crate::conversation::Happened;

pub enum News {
  OfChat(ChatId, Happened),
  LooksAt { window: u64, chat: Option<ChatId> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
  Asks {
    who: Who,
    question: Question,
  },
  Done {
    agent: String,
    said: String,
  },
  Stopped {
    agent: String,
    account: String,
    why: Failure,
  },
}

#[derive(Debug, PartialEq)]
pub enum Act {
  Show(ChatId, Box<Subject>),
  TakeAway(ChatId),
}

#[derive(Default)]
pub struct Board {
  chats: HashMap<ChatId, Own>,
  /// Which chat the person has before them in which window.
  looks: HashMap<u64, ChatId>,
}

#[derive(Default)]
struct Own {
  agent: String,
  account: String,
  said: Said,
  /// Those that wait for an answer and that the person has not seen.
  asked: BTreeMap<u64, Subject>,
  /// Until it is sure that nothing follows at once.
  over: Option<Subject>,
  shown: Shown,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Shown {
  /// An earlier runner may have shown something.
  #[default]
  Unknown,
  Nothing,
  Question(u64),
  End,
}

#[derive(Clone, Copy, PartialEq)]
enum About {
  Done,
  /// The work stands still until the person does something, also after it has failed.
  Needs,
}

impl About {
  fn is_wanted(self, notify: Notify) -> bool {
    match notify {
      Notify::DoneOrNeeds => true,
      Notify::OnlyNeeds => self == Self::Needs,
      Notify::Never => false,
    }
  }
}

impl Board {
  pub fn hear(&mut self, news: News, notify: &dyn Fn() -> Notify) -> Option<Act> {
    let (chat, happened) = match news {
      News::LooksAt { window, chat: None } => {
        self.looks.remove(&window);
        return None;
      }
      News::LooksAt {
        window,
        chat: Some(chat),
      } => {
        self.looks.insert(window, chat);
        return self.chats.entry(chat).or_default().has_nothing_to_tell(chat);
      }
      News::OfChat(chat, Happened::Deleted) => {
        self.looks.retain(|_, at| *at != chat);
        return self.chats.remove(&chat).unwrap_or_default().takes_away(chat);
      }
      News::OfChat(chat, happened) => (chat, happened),
    };
    let looks = &self.looks;
    let is_told = |about: About| !looks.values().any(|at| *at == chat) && about.is_wanted(notify());
    self.chats.entry(chat).or_default().hear(chat, happened, is_told)
  }
}

impl Own {
  fn hear(&mut self, chat: ChatId, happened: Happened, is_told: impl Fn(About) -> bool) -> Option<Act> {
    let entry = match happened {
      Happened::Begins { agent, account } => {
        (self.agent, self.account) = (agent, account);
        self.said = Said::default();
        return self.has_nothing_to_tell(chat);
      }
      Happened::Now(Now::Idle) => {
        let over = self.over.take()?;
        let about = match over {
          Subject::Done { .. } => About::Done,
          Subject::Asks { .. } | Subject::Stopped { .. } => About::Needs,
        };
        return is_told(about).then(|| self.shows(chat, Shown::End, over));
      }
      Happened::Now(Now::Working | Now::Waiting) | Happened::Deleted => return None,
      Happened::Entry(entry) => entry,
    };
    match &entry.what {
      What::Step(Step::Text(piece)) => self.said.add(piece),
      What::Step(Step::TakenBack(bytes)) => self.said.take_back(*bytes),
      What::Step(Step::ToolCall(_)) => self.said.calls(),
      What::Asked { who, question } if is_told(About::Needs) => {
        let asks = Subject::Asks {
          who: who.clone(),
          question: question.clone(),
        };
        self.asked.insert(entry.number, asks.clone());
        return Some(self.shows(chat, Shown::Question(entry.number), asks));
      }
      // Whoever answers one has all of them before them.
      What::Answered { .. } => {
        self.asked.clear();
        if let Shown::Question(_) = self.shown {
          return self.takes_away(chat);
        }
      }
      What::Withdrawn { question } => {
        self.asked.remove(question);
        if self.shown == Shown::Question(*question) {
          let other = self.asked.last_key_value();
          return match other.map(|(number, asks)| (*number, asks.clone())) {
            Some((number, asks)) => Some(self.shows(chat, Shown::Question(number), asks)),
            None => self.takes_away(chat),
          };
        }
      }
      What::Ended(ended) => {
        let said = mem::take(&mut self.said);
        let agent = self.agent.clone();
        self.over = match ended {
          Ended::Done => Some(Subject::Done {
            agent,
            said: said.answer(),
          }),
          Ended::Failed(why) => Some(Subject::Stopped {
            agent,
            account: self.account.clone(),
            why: why.clone(),
          }),
          Ended::Stopped | Ended::Interrupted => None,
        };
      }
      _ => {}
    }
    None
  }

  fn has_nothing_to_tell(&mut self, chat: ChatId) -> Option<Act> {
    self.asked.clear();
    self.over = None;
    self.takes_away(chat)
  }

  fn shows(&mut self, chat: ChatId, shown: Shown, what: Subject) -> Act {
    self.shown = shown;
    Act::Show(chat, what.into())
  }

  fn takes_away(&mut self, chat: ChatId) -> Option<Act> {
    let before = mem::replace(&mut self.shown, Shown::Nothing);
    (before != Shown::Nothing).then_some(Act::TakeAway(chat))
  }
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;

  use simpleharness_link::chat::{Entry, Reply};
  use simpleharness_link::question::{Choice, PlanReply, ProposedPlan};
  use simpleharness_link::told::Told;
  use simpleharness_link::turn::{FailureKind, Helped, HelperNews, ToolCall};

  use super::*;

  const CHAT: ChatId = 7;

  struct Chat {
    board: Board,
    notify: Notify,
    last: u64,
  }

  impl Chat {
    fn new() -> Self {
      Self {
        board: Board::default(),
        notify: Notify::DoneOrNeeds,
        last: 0,
      }
    }

    fn hears(&mut self, news: News) -> Option<Act> {
      let notify = self.notify;
      self.board.hear(news, &|| notify)
    }

    fn happens(&mut self, happened: Happened) -> Option<Act> {
      self.hears(News::OfChat(CHAT, happened))
    }

    fn begins(&mut self) -> Option<Act> {
      let (agent, account) = ("Codex".into(), "a".into());
      self.happens(Happened::Begins { agent, account })
    }

    fn enters(&mut self, what: What) -> Option<Act> {
      self.last += 1;
      let entry = Entry {
        number: self.last,
        at: 0,
        what,
        pictures: Vec::new(),
      };
      self.happens(Happened::Entry(Arc::new(entry)))
    }

    fn asks(&mut self, question: &str) -> (u64, Option<Act>) {
      let act = self.enters(asked(question));
      (self.last, act)
    }

    fn answers(&mut self, question: u64) -> Option<Act> {
      let reply = Reply::Dropped;
      self.enters(What::Answered { question, reply })
    }

    fn ends(&mut self, ended: Ended) -> Option<Act> {
      assert_eq!(self.enters(What::Ended(ended)), None, "something may follow");
      self.happens(Happened::Now(Now::Idle))
    }

    fn looks(&mut self, window: u64, chat: Option<ChatId>) -> Option<Act> {
      self.hears(News::LooksAt { window, chat })
    }
  }

  fn who() -> Who {
    Who {
      agent: "Codex".into(),
      helper_of: None,
      helper: None,
    }
  }

  fn choices(question: &str) -> Question {
    Question::Choices(vec![Choice {
      question: question.into(),
      options: Vec::new(),
      several: false,
    }])
  }

  fn asked(question: &str) -> What {
    let question = choices(question);
    What::Asked { who: who(), question }
  }

  fn shows_question(question: &str) -> Option<Act> {
    let (who, question) = (who(), choices(question));
    Some(Act::Show(CHAT, Subject::Asks { who, question }.into()))
  }

  fn shows_done(said: &str) -> Option<Act> {
    let (agent, said) = ("Codex".into(), said.into());
    Some(Act::Show(CHAT, Subject::Done { agent, said }.into()))
  }

  fn failure() -> Failure {
    Failure {
      kind: FailureKind::Other,
      told: Told::said("It broke."),
    }
  }

  fn text(text: &str) -> What {
    What::Step(Step::Text(text.into()))
  }

  const TAKES_AWAY: Option<Act> = Some(Act::TakeAway(CHAT));

  #[test]
  fn notice_says_that_an_agent_is_done_with_its_answer() {
    let mut told = Chat::new();
    told.begins();
    let call = ToolCall {
      id: "1".into(),
      tool: "read_file".into(),
      arguments: ().into(),
    };
    for what in [
      text("I look."),
      What::Step(Step::ToolCall(call)),
      text("Fix"),
      text("ed.x"),
      What::Step(Step::TakenBack(1)),
    ] {
      assert_eq!(told.enters(what), None);
    }
    assert_eq!(told.ends(Ended::Done), shows_done("Fixed."));
    // The next one has nothing of it.
    assert_eq!(told.begins(), TAKES_AWAY);
    assert_eq!(told.ends(Ended::Done), shows_done(""));
  }

  #[test]
  fn notice_waits_until_no_message_begins_the_next_turn() {
    let mut told = Chat::new();
    told.begins();
    told.enters(text("One."));
    let ended = || What::Ended(Ended::Done);
    assert_eq!(told.enters(ended()), None);
    // So a runner says that something follows at once.
    assert_eq!(told.happens(Happened::Now(Now::Working)), None);
    assert_eq!(told.enters(What::Said("And two?".into())), None);
    assert_eq!(told.begins(), None);
    told.enters(text("Two."));
    assert_eq!(told.enters(ended()), None);
    assert_eq!(told.happens(Happened::Now(Now::Working)), None);
    // What was to follow could not begin.
    assert_eq!(told.happens(Happened::Now(Now::Idle)), shows_done("Two."));
    assert_eq!(told.happens(Happened::Now(Now::Working)), None);
    assert_eq!(told.happens(Happened::Now(Now::Idle)), None);
  }

  #[test]
  fn notice_of_a_question_goes_with_its_answer_and_the_next_one_comes() {
    let mut told = Chat::new();
    told.begins();
    let (first, shown) = told.asks("One?");
    assert_eq!(shown, shows_question("One?"));
    assert_eq!(told.answers(first), TAKES_AWAY);
    let (second, shown) = told.asks("Two?");
    assert_eq!(shown, shows_question("Two?"));
    assert_eq!(told.answers(second), TAKES_AWAY);
    assert_eq!(told.ends(Ended::Done), shows_done(""));
  }

  #[test]
  fn notice_is_of_the_newest_question_that_nobody_has_seen() {
    let mut told = Chat::new();
    told.begins();
    let (first, _) = told.asks("One?");
    let (second, shown) = told.asks("Two?");
    assert_eq!(shown, shows_question("Two?"));
    assert_eq!(
      told.enters(What::Withdrawn { question: second }),
      shows_question("One?")
    );
    assert_eq!(told.enters(What::Withdrawn { question: first }), TAKES_AWAY);

    let (first, _) = told.asks("One?");
    told.asks("Two?");
    assert_eq!(told.enters(What::Withdrawn { question: first }), None);
    let (third, _) = told.asks("Three?");
    // They have the others before them as well.
    assert_eq!(told.answers(third), TAKES_AWAY);
    assert_eq!(told.answers(second), None);
  }

  #[test]
  fn notice_never_comes_about_the_chat_that_somebody_looks_at() {
    let mut told = Chat::new();
    told.looks(1, Some(CHAT + 1));
    // An earlier runner may have told something of it.
    assert_eq!(told.looks(2, Some(CHAT)), TAKES_AWAY);
    assert_eq!(told.looks(2, Some(CHAT)), None);
    told.begins();
    let (seen, shown) = told.asks("One?");
    assert_eq!(shown, None);
    assert_eq!(told.looks(2, None), None);
    let (question, shown) = told.asks("Two?");
    assert_eq!(shown, shows_question("Two?"));
    assert_eq!(
      told.enters(What::Withdrawn { question }),
      TAKES_AWAY,
      "the first one was seen"
    );
    told.answers(seen);
    assert_eq!(told.ends(Ended::Done), shows_done(""));
    assert_eq!(told.looks(1, Some(CHAT)), TAKES_AWAY);
    told.begins();
    assert_eq!(told.ends(Ended::Done), None);
    // Of two windows with the same chat one still shows it.
    told.looks(2, Some(CHAT));
    told.looks(1, None);
    told.begins();
    assert_eq!(told.ends(Ended::Done), None);
    told.looks(2, Some(CHAT + 1));
    assert_eq!(told.happens(Happened::Now(Now::Idle)), None, "its end was seen");
  }

  #[test]
  fn notice_comes_only_for_what_the_person_did_not_do() {
    let mut told = Chat::new();
    for ended in [Ended::Stopped, Ended::Interrupted] {
      told.begins();
      told.asks("One?");
      assert_eq!(told.enters(What::Withdrawn { question: told.last }), TAKES_AWAY);
      assert_eq!(told.ends(ended), None);
    }
    told.begins();
    for what in [
      HelperNews::Step(Step::Text("Hello.".into())),
      HelperNews::Ended(Ended::Failed(failure())),
      HelperNews::Ended(Ended::Done),
    ] {
      assert_eq!(told.enters(What::Helped(Helped { helper: 1, what })), None);
    }
    assert_eq!(told.ends(Ended::Done), shows_done(""));
  }

  #[test]
  fn notice_comes_as_the_settings_say() {
    let stopped = Subject::Stopped {
      agent: "Codex".into(),
      account: "a".into(),
      why: failure(),
    };
    for (notify, needs, done) in [
      (Notify::DoneOrNeeds, true, true),
      (Notify::OnlyNeeds, true, false),
      (Notify::Never, false, false),
    ] {
      let mut told = Chat::new();
      told.notify = notify;
      told.begins();
      let plan = Question::Plan(ProposedPlan {
        title: "Skip them".into(),
        plan: "1.".into(),
      });
      let asked = |question| What::Asked { who: who(), question };
      assert_eq!(told.enters(asked(plan)).is_some(), needs, "{notify:?}");
      let reply = Reply::Plan(PlanReply::Start { allow_edits: false });
      let question = told.last;
      let answered = told.enters(What::Answered { question, reply });
      assert_eq!(answered.is_some(), needs, "{notify:?}");
      assert_eq!(told.ends(Ended::Done).is_some(), done, "{notify:?}");
      told.begins();
      let shown = told.ends(Ended::Failed(failure()));
      assert_eq!(
        shown,
        needs.then(|| Act::Show(CHAT, stopped.clone().into())),
        "{notify:?}"
      );
    }
  }

  #[test]
  fn notice_goes_with_its_chat() {
    let mut told = Chat::new();
    told.begins();
    told.asks("One?");
    assert_eq!(told.happens(Happened::Deleted), TAKES_AWAY);
    assert_eq!(told.happens(Happened::Now(Now::Idle)), None);
  }

  #[test]
  fn notice_comes_for_each_of_ten_chats_that_end_at_once() {
    let mut board = Board::default();
    let mut shown = 0;
    let ended = Entry {
      number: 1,
      at: 0,
      what: What::Ended(Ended::Done),
      pictures: Vec::new(),
    };
    let ended = Happened::Entry(Arc::new(ended));
    for happened in [ended, Happened::Now(Now::Idle)] {
      for chat in 1..=10 {
        let act = board.hear(News::OfChat(chat, happened.clone()), &Notify::default);
        shown += usize::from(matches!(act, Some(Act::Show(of, _)) if of == chat));
      }
    }
    assert_eq!(shown, 10);
  }
}
