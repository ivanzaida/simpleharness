use std::collections::BTreeMap;
use std::sync::Arc;

use simpleharness_core::remote::{GivesWay, Phones};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, What};
use simpleharness_link::phone::{
  Account, Agent, Answer, Answered, Ask, Asked, Asks, Became, Broke, Chat, Goes, Lasts, Line, Message, News, Now,
  Phone, Picked, Project, Reply, Stands, Transcript, WhenItGoes, With,
};
use simpleharness_link::window::{Heard, Link};

use super::Practice;
use super::screen::{Screen, soon};

/// What the app on a phone knows of a computer.
struct Held {
  link: Link<Phone>,
  heard: Heard<Phone>,
  projects: Vec<Project>,
  accounts: Vec<Account>,
  chats: Option<BTreeMap<ChatId, Chat>>,
  open: ChatId,
  look: u64,
  shows: Transcript,
  stands: Stands,
  lost: Option<String>,
}

impl Held {
  async fn new(practice: &Practice) -> Self {
    let phones = Phones::new(GivesWay::new(Arc::new(practice.local())), "Pocket");
    let (link, heard) = soon(Link::open(&phones)).await.unwrap();
    let mut held = Self {
      link,
      heard,
      projects: Vec::new(),
      accounts: Vec::new(),
      chats: None,
      open: 0,
      look: 0,
      shows: Transcript::default(),
      stands: Stands::default(),
      lost: None,
    };
    held.asks(Ask::Follow).await;
    held.until(|held| held.chats.is_some()).await;
    held
  }

  async fn asks(&self, ask: Ask) -> Reply {
    soon(self.link.ask(ask)).await.unwrap().unwrap()
  }

  async fn refused(&self, ask: Ask) -> String {
    soon(self.link.ask(ask)).await.unwrap().unwrap_err()
  }

  async fn until(&mut self, is_so: impl Fn(&Self) -> bool) {
    while !is_so(self) {
      let news = soon(self.heard.next()).await.unwrap();
      self.hears(news);
    }
  }

  fn hears(&mut self, news: News) {
    match news {
      News::Projects { all } => self.projects = all,
      News::Accounts { all, .. } => self.accounts = all,
      News::Chats { all } => self.chats = Some(all.into_iter().map(|chat| (chat.id, chat)).collect()),
      News::Chat(chat) => {
        self.chats.as_mut().unwrap().insert(chat.id, *chat);
      }
      News::Gone { chat } => {
        self.chats.as_mut().unwrap().remove(&chat);
      }
      News::Talk(talked) if talked.look == self.look => self.shows.takes(talked),
      News::Stands(stands) if stands.look == self.look => self.stands = *stands,
      News::Lost { look, why } if look == self.look => self.lost = Some(why),
      News::Talk(_) | News::Stands(_) | News::Lost { .. } => {}
      News::Unknown => panic!("a phone of the same version knows all"),
    }
  }

  async fn opens(&mut self, chat: ChatId) {
    self.look += 1;
    (self.open, self.shows, self.stands) = (chat, Transcript::default(), Stands::default());
    let look = self.look;
    assert_eq!(self.asks(Ask::Open { chat, look }).await, Reply::Done);
  }

  fn with(&self) -> With {
    let mut accounts = self.accounts.iter();
    let account = accounts.find(|account| account.agent == Agent::Claude && account.name == "Work");
    With {
      account: account.unwrap().id.clone(),
      ..With::default()
    }
  }

  async fn begins(&mut self, text: &str) -> ChatId {
    let ask = Ask::Begin {
      project: self.projects[0].id.clone(),
      mode: Mode::Write,
      message: words(text),
      with: self.with(),
    };
    let Reply::Begun { chat } = self.asks(ask).await else {
      panic!("it has not begun");
    };
    self.opens(chat).await;
    chat
  }

  async fn is_asked(&mut self) -> Asked {
    self.until(|held| !held.stands.asks.is_empty()).await;
    self.stands.asks[0].clone()
  }

  async fn answers(&mut self, question: u64, answer: Answer) {
    let chat = self.open;
    self.asks(Ask::Answer { chat, question, answer }).await;
    let is_answered = |held: &Self| held.stands.asks.iter().all(|asked| asked.question != question);
    self.until(is_answered).await;
  }

  fn now(&self) -> Option<Now> {
    self.chats.as_ref()?.get(&self.open).map(|chat| chat.now)
  }

  async fn is(&mut self, now: Now) {
    self.until(|held| held.now() == Some(now)).await;
  }
}

fn words(text: &str) -> Message {
  Message {
    text: text.into(),
    pictures: Vec::new(),
  }
}

async fn with_a_project() -> (Practice, Held) {
  let practice = Practice::new().await;
  let _ = practice.chat(None).await;
  let mut held = Held::new(&practice).await;
  held
    .until(|held| !held.projects.is_empty() && !held.accounts.is_empty())
    .await;
  (practice, held)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_begins_a_chat_allows_its_command_and_reads_what_that_printed() {
  let (_practice, mut held) = with_a_project().await;
  assert_eq!(held.projects[0].name, "ferry-times");
  let chat = held.begins("command").await;
  let asked = held.is_asked().await;
  let Asks::Command {
    command, why, in_chat, ..
  } = asked.what
  else {
    panic!("{:?} is no command", asked.what);
  };
  assert!(why.is_some() && in_chat == Some(Lasts::Command), "{why:?} {in_chat:?}");
  held.is(Now::WantsCommand).await;
  held.answers(asked.question, Answer::Allow { in_chat: false }).await;
  held.is(Now::Done).await;
  held
    .until(|held| matches!(held.shows.lines.last(), Some(Line::Text { .. })))
    .await;

  let lines = &held.shows.lines;
  assert!(
    matches!(&lines[0], Line::You { text, meanwhile: false, .. } if text == "command"),
    "{lines:?}"
  );
  assert!(
    matches!(
      &lines[1],
      Line::Agent {
        agent: Agent::Claude,
        ..
      }
    ),
    "{lines:?}"
  );
  let steps = lines.iter().filter_map(|line| match line {
    Line::Steps { all, works } => Some((all, works)),
    _ => None,
  });
  let steps: Vec<_> = steps.collect();
  assert!(steps.iter().all(|(_, works)| !*works));
  let mut all = steps.iter().flat_map(|(all, _)| all.iter());
  let ran = all.find(|did| did.what == command).expect("the command is a step");
  assert_eq!((ran.became, ran.exit, ran.opens), (Became::Done, Some(0), true));
  let step = ran.id.clone();
  let Reply::Step(inside) = held.asks(Ask::Step { chat, step }).await else {
    panic!("it is a step");
  };
  assert!(inside.output.is_some_and(|output| !output.trim().is_empty()));
  let listed = &held.chats.as_ref().unwrap()[&chat];
  assert_eq!(
    (listed.agent, listed.agent_name.as_str()),
    (Agent::Claude, "Claude Code")
  );
  assert!(listed.does.is_none() && !listed.title.is_empty());
  assert_eq!(held.stands.with.as_ref().unwrap().account, held.with().account);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_sees_what_waits_changes_it_and_stops_the_agent() {
  let (_practice, mut held) = with_a_project().await;
  let chat = held.begins("wait").await;
  let question = held.is_asked().await.question;
  held.answers(question, Answer::Allow { in_chat: false }).await;
  let long = format!("read {}", "and look at it ".repeat(100));
  for text in [long.as_str(), "question"] {
    let (message, with) = (words(text), held.with());
    held.asks(Ask::Say { chat, message, with }).await;
  }
  held.until(|held| held.stands.waiting.len() == 2).await;
  let first = held.stands.waiting[0].clone();
  assert!(first.goes == WhenItGoes::Later && first.words.len() < long.len());
  let waiting = first.number;
  let whole = held.asks(Ask::Whole { chat, waiting }).await;
  assert_eq!(
    whole,
    Reply::Whole {
      message: Some(words(&long))
    }
  );
  let message = words("read it all");
  held.asks(Ask::Change { chat, waiting, message }).await;
  held
    .until(|held| held.stands.waiting.iter().any(|waiting| waiting.words == "read it all"))
    .await;
  assert_eq!(held.stands.waiting.len(), 2);
  for number in held
    .stands
    .waiting
    .iter()
    .map(|waiting| waiting.number)
    .collect::<Vec<_>>()
  {
    held.asks(Ask::DoNotSend { chat, waiting: number }).await;
  }
  held.until(|held| held.stands.waiting.is_empty()).await;
  let gone = held.asks(Ask::Whole { chat, waiting }).await;
  assert_eq!(gone, Reply::Whole { message: None });
  held.asks(Ask::Stop { chat }).await;
  held.is(Now::Stopped).await;
  let stopped = Line::Broke { broke: Broke::Stopped };
  held.until(|held| held.shows.lines.last() == Some(&stopped)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_answers_a_question_and_starts_a_plan() {
  let (_practice, mut held) = with_a_project().await;
  let chat = held.begins("question").await;
  let asked = held.is_asked().await;
  held.is(Now::HasQuestion).await;
  let Asks::Questions { all } = asked.what else {
    panic!("{:?} is no question", asked.what);
  };
  let label = all[0].options[0].label.clone();
  let picked = Picked {
    labels: vec![label.clone()],
    words: None,
  };
  held.answers(asked.question, Answer::Picked { all: vec![picked] }).await;
  let answers = Line::Answers {
    all: vec![Answered {
      asked: all[0].question.clone(),
      said: Some(label),
    }],
  };
  held.until(|held| held.shows.lines.contains(&answers)).await;
  held.is(Now::Done).await;

  let (message, with) = (words("propose"), held.with());
  held.asks(Ask::Say { chat, message, with }).await;
  let asked = held.is_asked().await;
  held.is(Now::HasPlan).await;
  assert!(matches!(asked.what, Asks::Plan { .. }));
  // Only what fits the question counts.
  let wrong = Ask::Answer {
    chat,
    question: asked.question,
    answer: Answer::Allow { in_chat: false },
  };
  assert!(!held.refused(wrong).await.is_empty());
  let start = Answer::StartPlan { allow_edits: true };
  held.answers(asked.question, start).await;
  held.is(Now::Done).await;
  let mut changes = held.shows.lines.iter().filter_map(|line| match line {
    Line::Steps { all, .. } => all.iter().find(|did| did.lines.is_some()),
    _ => None,
  });
  let changed = changes.next_back().expect("the plan changes a file").id.clone();
  let Reply::Step(inside) = held.asks(Ask::Step { chat, step: changed }).await else {
    panic!("it is a step");
  };
  assert!(!inside.changes[0].shows.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_follows_a_plan_and_a_long_chat_from_its_end() {
  let (_practice, mut held) = with_a_project().await;
  let chat = held.begins("plan").await;
  held
    .until(|held| {
      let chats = held.chats.as_ref().unwrap();
      chats.get(&chat).is_some_and(|chat| chat.plans.is_some())
    })
    .await;
  held.is(Now::Done).await;
  let is_done = |held: &Held| {
    held.shows.lines.iter().any(|line| match line {
      Line::Plan { steps } => steps.iter().all(|step| step.goes == Goes::Done),
      _ => false,
    })
  };
  held.until(is_done).await;
  // Those that wait go to the agent together, as one turn.
  for _ in 0..30 {
    let there = held.shows.before + held.shows.lines.len();
    let (message, with) = (words("next"), held.with());
    held.asks(Ask::Say { chat, message, with }).await;
    let is_answered = |held: &Held| {
      let is_longer = held.shows.before + held.shows.lines.len() >= there + 2;
      is_longer && matches!(held.shows.lines.last(), Some(Line::Text { .. }))
    };
    held
      .until(|held| is_answered(held) && held.now() == Some(Now::Done))
      .await;
  }
  let said = |held: &Held| {
    let own = held.shows.lines.iter().filter(|line| matches!(line, Line::You { .. }));
    own.count()
  };
  assert_eq!(held.shows.lines.len(), 60);
  held.opens(chat).await;
  held.until(|held| held.shows.lines.len() == 60).await;
  let (before, seen) = (held.shows.before, held.shows.lines.clone());
  let look = held.look;
  held.asks(Ask::Older { look }).await;
  held.until(|held| held.shows.before == 0).await;
  assert_eq!(held.shows.lines[before..], seen);
  assert_eq!(said(&held), 31);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_renames_puts_away_and_deletes_a_chat() {
  let (_practice, mut held) = with_a_project().await;
  let chat = held.begins("next").await;
  held.is(Now::Done).await;
  let title = "Ferry times".to_owned();
  held.asks(Ask::Rename { chat, title }).await;
  held.asks(Ask::PutAway { chat, away: true }).await;
  held
    .until(|held| {
      let chat = &held.chats.as_ref().unwrap()[&chat];
      chat.title == "Ferry times" && chat.put_away
    })
    .await;
  let all = held.asks(Ask::Worktrees { chat }).await;
  assert_eq!(all, Reply::Worktrees { all: Vec::new() });
  held.asks(Ask::Delete { chat, seen: Vec::new() }).await;
  held
    .until(|held| !held.chats.as_ref().unwrap().contains_key(&chat) && held.lost.is_some())
    .await;
  assert!(!held.refused(Ask::Unknown).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_is_named_with_what_was_written_on_it() {
  let (practice, mut held) = with_a_project().await;
  let chat = held.begins("wait").await;
  let question = held.is_asked().await.question;
  held.answers(question, Answer::Allow { in_chat: false }).await;
  let (message, with) = (words("question"), held.with());
  held.asks(Ask::Say { chat, message, with }).await;
  held.until(|held| held.stands.waiting.len() == 1).await;
  held.asks(Ask::Stop { chat }).await;
  held.is(Now::Stopped).await;
  let waiting = held.stands.waiting[0].number;
  held.asks(Ask::Steer { chat, waiting }).await;
  held.is_asked().await;

  let mut screen = practice.window().await;
  screen.open(chat).await;
  let phones = |screen: &Screen| {
    let entries = screen.open[&chat].entries.iter();
    let said = entries.filter(|entry| matches!(entry.what, What::Said(_) | What::SaidMeanwhile(_)));
    said.map(|entry| entry.device.clone()).collect::<Vec<_>>()
  };
  screen.until(|screen| phones(screen).len() == 2).await;
  assert_eq!(phones(&screen), [Some("Pocket".to_owned()), Some("Pocket".to_owned())]);
}
