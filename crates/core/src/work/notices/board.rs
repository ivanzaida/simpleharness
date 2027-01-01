use std::collections::{BTreeMap, HashMap};
use std::mem;

use simpleharness_link::chat::{ChatId, Compacted, Now, Question, What};
use simpleharness_link::goal::{By, Goal, State, Why};
use simpleharness_link::question::Who;
use simpleharness_link::scripts::{Script, ScriptNews};
use simpleharness_link::settings::Notify;
use simpleharness_link::turn::{Ended, Failure, Helped, HelperNews, Step};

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
    helper_name: Option<String>,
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
  NotSummedUp {
    agent: String,
    account: String,
    why: Failure,
  },
  GoalReached {
    condition: String,
    judge: Option<String>,
  },
  GoalStandsStill {
    condition: String,
    why: Why,
  },
  OfScript {
    script: Script,
    title: String,
    text: String,
  },
}

impl Subject {
  pub fn about(&self) -> About {
    match self {
      Self::Done { .. } | Self::GoalReached { .. } | Self::OfScript { .. } => About::Done,
      Self::Asks { .. } | Self::Stopped { .. } | Self::NotSummedUp { .. } | Self::GoalStandsStill { .. } => {
        About::Needs
      }
    }
  }
}

#[derive(Debug, PartialEq)]
pub enum Act {
  Show(ChatId, Box<Subject>),
  TakeAway(ChatId),
}

#[derive(Default)]
pub struct Board {
  chats: HashMap<ChatId, Own>,
  chat_by_window: HashMap<u64, ChatId>,
}

#[derive(Default)]
struct Own {
  agent: String,
  account: String,
  said: Said,
  helpers: HashMap<u32, String>,
  unseen: BTreeMap<u64, Subject>,
  /// Until it is sure that nothing follows at once.
  over: Option<Subject>,
  compacts_alone: bool,
  shown: Shown,
  scripts: HashMap<u64, Script>,
  works_for_goal: bool,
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
pub enum About {
  Done,
  /// The work stands still until the person does something, also after it has failed.
  Needs,
}

impl About {
  pub fn is_wanted(self, notify: Notify) -> bool {
    match notify {
      Notify::DoneOrNeeds => true,
      Notify::OnlyNeeds => self == Self::Needs,
      Notify::Never => false,
    }
  }
}

/// `None` if nobody has to hear of it: the person has done it themselves, or the runner ends.
fn of_goal(goal: Goal) -> Option<Subject> {
  let Goal {
    condition, state, last, ..
  } = goal;
  match state {
    State::Reached => Some(Subject::GoalReached {
      condition,
      judge: last.and_then(|last| match last.by {
        By::Model { name, .. } => Some(name),
        By::Command { .. } => None,
      }),
    }),
    State::StandsStill(Why::Interrupted) => None,
    State::StandsStill(why) => Some(Subject::GoalStandsStill { condition, why }),
    State::AtWork | State::WaitsForOthers | State::Checking | State::Paused => None,
  }
}

impl Board {
  pub fn hear(&mut self, news: News, notify: &dyn Fn() -> Notify) -> Option<Act> {
    let (chat, happened) = match news {
      News::LooksAt { window, chat: None } => {
        self.chat_by_window.remove(&window);
        return None;
      }
      News::LooksAt {
        window,
        chat: Some(chat),
      } => {
        self.chat_by_window.insert(window, chat);
        return self.chats.entry(chat).or_default().has_nothing_to_tell(chat);
      }
      News::OfChat(chat, Happened::Deleted) => {
        self.chat_by_window.retain(|_, at| *at != chat);
        return self.chats.remove(&chat).unwrap_or_default().takes_away(chat);
      }
      News::OfChat(chat, happened) => (chat, happened),
    };
    let chat_by_window = &self.chat_by_window;
    let is_told = |about: About| !chat_by_window.values().any(|at| *at == chat) && about.is_wanted(notify());
    self.chats.entry(chat).or_default().hear(chat, happened, is_told)
  }
}

impl Own {
  fn hear(&mut self, chat: ChatId, happened: Happened, is_told: impl Fn(About) -> bool) -> Option<Act> {
    let entry = match happened {
      Happened::Begins { agent, account } => {
        (self.agent, self.account) = (agent, account);
        self.said = Said::default();
        self.over = None;
        // A helper or a command in JavaScript can still wait for an answer, and nobody need have seen that.
        return match self.shown {
          Shown::Question(_) => None,
          _ => self.shows_newest_question(chat),
        };
      }
      Happened::Now(Now::Idle) => {
        // It only waits for what runs beside it, and goes on by itself.
        let over = self
          .over
          .take()
          .filter(|over| !self.works_for_goal || over.about() == About::Needs)?;
        return is_told(over.about()).then(|| self.shows(chat, Shown::End, over));
      }
      Happened::Now(Now::Working | Now::Waiting) | Happened::Deleted => return None,
      Happened::Goal(goal) => {
        self.works_for_goal = goal.as_ref().is_some_and(|goal| goal.state.is_at_work());
        let over = of_goal(*goal?)?;
        self.over = None;
        return is_told(over.about()).then(|| self.shows(chat, Shown::End, over));
      }
      Happened::Entry(entry) => entry,
    };
    match &entry.what {
      What::Step(Step::Text(piece)) => self.said.add(piece),
      What::Step(Step::TakenBack(bytes)) => self.said.take_back(*bytes),
      What::Step(Step::ToolCall(_)) => self.said.calls(),
      What::Asked { who, question } if is_told(About::Needs) => {
        let asks = Subject::Asks {
          who: who.clone(),
          helper_name: who.helper.and_then(|helper| self.helpers.get(&helper).cloned()),
          question: question.clone(),
        };
        self.unseen.insert(entry.number, asks.clone());
        return Some(self.shows(chat, Shown::Question(entry.number), asks));
      }
      // Whoever answers one has all of them before them.
      What::Answered { .. } => {
        self.unseen.clear();
        if let Shown::Question(_) = self.shown {
          return self.takes_away(chat);
        }
      }
      What::Withdrawn { question } => {
        self.unseen.remove(question);
        if self.shown == Shown::Question(*question) {
          return self.shows_newest_question(chat);
        }
      }
      What::Helped(Helped {
        helper,
        what: HelperNews::Begun { name, .. },
      }) => {
        self.helpers.insert(*helper, name.clone());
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
      // It can take minutes. Whoever looks at the chat as it begins has seen what the turn before has come to.
      What::Compacts { by, alone, .. } => {
        self.compacts_alone = *alone;
        self.over = self.over.take().filter(|over| is_told(over.about()));
        (self.agent, self.account) = (by.agent.clone(), by.account.clone());
      }
      // Nobody has asked for the other one, and what the turn has come to counts more.
      What::Compacted(Compacted::Failed(why)) if !self.compacts_alone => {
        self.over = Some(Subject::NotSummedUp {
          agent: self.agent.clone(),
          account: self.account.clone(),
          why: why.clone(),
        });
      }
      What::Runs { name, whose, .. } => {
        let (name, whose) = (name.clone(), whose.clone());
        let run = entry.number;
        self.scripts.insert(run, Script { run, name, whose });
      }
      What::OfScript { run, what } => match what {
        ScriptNews::Notice { title, text } if is_told(About::Done) => {
          let says = Subject::OfScript {
            script: self.scripts.get(run)?.clone(),
            title: title.clone(),
            text: text.clone(),
          };
          return Some(self.shows(chat, Shown::End, says));
        }
        ScriptNews::Ended(_) => _ = self.scripts.remove(run),
        _ => {}
      },
      _ => {}
    }
    None
  }

  fn has_nothing_to_tell(&mut self, chat: ChatId) -> Option<Act> {
    self.unseen.clear();
    self.over = None;
    self.takes_away(chat)
  }

  fn shows_newest_question(&mut self, chat: ChatId) -> Option<Act> {
    let newest = self.unseen.last_key_value();
    match newest.map(|(number, asks)| (*number, asks.clone())) {
      Some((number, asks)) => Some(self.shows(chat, Shown::Question(number), asks)),
      None => self.takes_away(chat),
    }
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

  use simpleharness_link::chat::{Begun, Entry, Reply};
  use simpleharness_link::commands::Whose;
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
        thinking_since: None,
        number: self.last,
        at: 0,
        what,
        pictures: Vec::new(),
        planned_by: None,
        was_planned: false,
        command: None,
        device: None,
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
      script: None,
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
    let helper_name = None;
    Some(Act::Show(
      CHAT,
      Subject::Asks {
        who,
        helper_name,
        question,
      }
      .into(),
    ))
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

  fn begun(name: &str) -> HelperNews {
    HelperNews::Begun {
      by: Begun {
        agent: "Codex".into(),
        account: "a".into(),
        model: None,
        effort: None,
      },
      name: name.into(),
      task: "Look.".into(),
      call: "1".into(),
      terms: Box::default(),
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
      What::Step(Step::Thought("Leave this out.".into())),
      text("Fix"),
      text("ed.x"),
      What::Step(Step::TakenBack(1)),
    ] {
      assert_eq!(told.enters(what), None);
    }
    assert_eq!(told.ends(Ended::Done), shows_done("Fixed."));
    assert_eq!(told.begins(), TAKES_AWAY);
    assert_eq!(told.ends(Ended::Done), shows_done(""), "nothing of the turn before");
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

  fn compacts(alone: bool) -> What {
    What::Compacts {
      by: Begun {
        agent: "Claude Code".into(),
        account: "b".into(),
        model: None,
        effort: None,
      },
      keep: String::new(),
      alone,
    }
  }

  #[test]
  fn notice_of_a_turn_comes_after_the_chat_is_summed_up() {
    let not_summed_up = Subject::NotSummedUp {
      agent: "Claude Code".into(),
      account: "b".into(),
      why: failure(),
    };
    for (compacted, shown) in [
      (Compacted::Memory(Box::default()), shows_done("One.")),
      (Compacted::Stopped, shows_done("One.")),
      (Compacted::Interrupted, shows_done("One.")),
      (
        Compacted::Failed(failure()),
        Some(Act::Show(CHAT, not_summed_up.into())),
      ),
    ] {
      let mut told = Chat::new();
      told.begins();
      told.enters(text("One."));
      for what in [What::Ended(Ended::Done), compacts(false), What::Compacted(compacted)] {
        assert_eq!(told.enters(what), None);
        assert_eq!(told.happens(Happened::Now(Now::Working)), None);
      }
      assert_eq!(told.happens(Happened::Now(Now::Idle)), shown);
    }
  }

  #[test]
  fn notice_of_a_turn_stays_that_of_the_turn_if_the_app_could_not_compact_by_itself() {
    let mut told = Chat::new();
    told.begins();
    let failed = || What::Compacted(Compacted::Failed(failure()));
    for what in [
      compacts(true),
      failed(),
      text("One."),
      What::Ended(Ended::Done),
      compacts(true),
      failed(),
    ] {
      assert_eq!(told.enters(what), None);
      assert_eq!(told.happens(Happened::Now(Now::Working)), None);
    }
    let done = Subject::Done {
      agent: "Claude Code".into(),
      said: "One.".into(),
    };
    assert_eq!(
      told.happens(Happened::Now(Now::Idle)),
      Some(Act::Show(CHAT, done.into()))
    );
  }

  #[test]
  fn notice_of_a_turn_that_somebody_saw_end_does_not_come_after_the_chat_is_summed_up() {
    let mut told = Chat::new();
    told.looks(1, Some(CHAT));
    told.begins();
    told.enters(What::Ended(Ended::Done));
    told.enters(compacts(false));
    told.looks(1, None);
    told.enters(What::Compacted(Compacted::Memory(Box::default())));
    assert_eq!(told.happens(Happened::Now(Now::Idle)), None);

    // One that is there goes only once it is seen.
    told.begins();
    assert_eq!(told.ends(Ended::Done), shows_done(""));
    assert_eq!(told.enters(compacts(false)), None);
    told.enters(What::Compacted(Compacted::Memory(Box::default())));
    assert_eq!(told.happens(Happened::Now(Now::Idle)), None);
    assert_eq!(told.looks(1, Some(CHAT)), TAKES_AWAY);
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
  fn notice_of_a_helper_that_asks_stays_while_turns_begin_by_themselves() {
    let of_helper = Who {
      helper_of: Some("Codex".into()),
      helper: Some(2),
      ..who()
    };
    let question = choices("Which route?");
    let shows_it = || {
      let asks = Subject::Asks {
        who: of_helper.clone(),
        helper_name: Some("routes".into()),
        question: question.clone(),
      };
      Some(Act::Show(CHAT, asks.into()))
    };
    let mut told = Chat::new();
    told.begins();
    let what = begun("routes");
    told.enters(What::Helped(Helped { helper: 2, what }));
    told.enters(What::Ended(Ended::Done));
    let asked = || What::Asked {
      who: of_helper.clone(),
      question: question.clone(),
    };
    assert_eq!(told.enters(asked()), shows_it());
    let of_routes = told.last;

    for _ in 0..2 {
      assert_eq!(told.begins(), None);
      let (own, shown) = told.asks("And now?");
      assert_eq!(shown, shows_question("And now?"));
      assert_eq!(told.enters(What::Withdrawn { question: own }), shows_it());
      assert_eq!(told.enters(What::Ended(Ended::Done)), None);
      assert_eq!(told.happens(Happened::Now(Now::Waiting)), None);
    }

    told.enters(What::Runs {
      called: None,
      name: "winter".into(),
      whose: Whose::Person,
      file: String::new(),
      text: String::new(),
    });
    let (run, title, text) = (told.last, "Winter".into(), "It snows.".into());
    let what = ScriptNews::Notice { title, text };
    assert!(told.enters(What::OfScript { run, what }).is_some());
    assert_eq!(told.begins(), shows_it(), "the other one has taken its place");
    assert_eq!(told.enters(What::Withdrawn { question: of_routes }), TAKES_AWAY);

    assert_eq!(told.enters(asked()), shows_it());
    assert_eq!(told.looks(1, Some(CHAT)), TAKES_AWAY);
    told.looks(1, None);
    assert_eq!(told.begins(), None, "somebody has seen it");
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
      thinking_since: None,
      number: 1,
      at: 0,
      what: What::Ended(Ended::Done),
      pictures: Vec::new(),
      planned_by: None,
      was_planned: false,
      command: None,
      device: None,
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
