use std::collections::{BTreeSet, HashMap};
use std::{iter, mem};

use serde_json::Value;
use simpleharness_link::approval::Decision;
use simpleharness_link::chat::{Compacted, Entry, Picture, Question, Reply, What};
use simpleharness_link::commands::{Command, Whose};
use simpleharness_link::goal::Checked;
use simpleharness_link::memory::{self as link, Memory, SaidBefore};
use simpleharness_link::question::{Choice, Picked};
use simpleharness_link::scripts::Script;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, FailureKind, Helped, HelperNews, Step, ToolCall, take_back};
use simpleharness_link::wire::LONGEST_MESSAGE;
use simpleharness_link::woken::Became;

use super::goal::words as goal;
use super::memory::{Cover, SpelledOut, cover_stream, cover_what_the_app_tells};
use super::waiting::size_of_text;
use super::woken::words;
use super::{later, memory};
use crate::agent::{CHAT_BEGINS, Part};
use crate::tools::present_plan::{self, told::retold};

/// In bytes, some 50,000 tokens. An agent whose model has no room for that beside its work shortens it by its parts.
const MOST_TOLD: usize = 200_000;
/// What was told can be why a turn failed: it is too long, or has a picture that the API does not take. Told alike, it
/// would make every later turn fail too, so what was refused this often is shortened.
const MOST_REFUSED: u32 = 2;
const MOST_TOLD_SHORTENED: usize = 20_000;
const LONGEST_SHORTENED: usize = 2_000;
const LONGEST_RESULT: usize = 10_000;
/// The APIs have a limit for all pictures of a request together.
pub(crate) const MOST_PICTURES: usize = 20;
const LONGEST_TARGET: usize = 200;

const NEW_HERE: &str = "This chat went on before you came to it. Here is what was said so far, the oldest first, and which \
                        tools were used on what.";
const BACK_AGAIN: &str = "Since you were last asked, others have worked in this chat. Here is what you missed, the \
                          oldest first, and which tools were used on what.";
const SUMMED_UP: &str = "You have worked in this chat before. Your conversation has begun anew, because the user wanted the chat \
                         summed up for you. This is the summary that you wrote of all that was before:";
const MEMORY: &str = "This chat has gone on for so long that its memory takes the place of all that was said and done before. All agents \
                      of the chat go on from the same one. The app has written it from what it has itself, and an agent of this \
                      chat the last parts, from \"Decided\" on. What is not in it, `chat_history` can look up word for word:";
const PICTURES_OF_LAST: &str = "This belongs to the last message that the memory has of the user.";
const PICTURES_OF_TURN: &str = "This belongs to the message that your turn is about.";
const ABOUT: &str = "This is what your turn is about, and what it tells you still counts:";
const TURN_GOES_ON: &str = "This comes from the app that you are in: your context was nearly full, so the memory of the chat was \
                            written in the middle of your turn. The user sees one turn that goes on, so go on with the work where \
                            it stands, without a greeting and without a word about this. What the memory says is done is done: do \
                            none of it a second time.";
const SINCE_THEN: &str =
  "Here is what was said in this chat since then, the oldest first, and which tools were used on what.";
const UNREAD: &str = "Here is what the user had written before, and what no agent has begun with yet.";
const AGAIN: &str = "Your last turn ended before you had said or done anything, and nobody has worked in this chat since. \
                     Here is what the user had written, in case it did not arrive.";
const CUT_OFF: &str = "Your last answer was cut off before it was finished.";
const LAST_OF_IT: &str = "Here is the last that you had said and done in it, in case it is missing in your own \
                          conversation.";
const LAST_OF_BOTH: &str = "Here is the last of it, with what the user has written to you meanwhile, in case it is \
                            missing in your own conversation.";
const NOTHING_YET: &str = "Your last turn ended before you had said or done anything about what you were last sent.";
const LEFT_OUT: &str = "(What came before this is left out, because it is too long.)\n\n";
const NEW_MESSAGE: &str = "This is the user's new message to you:";
const NEW_PLANNED: &str = "This is the new message to you:";
const LATER_COUNTS: &str = "Your turn is about several messages of the user, in the order in which they were sent. Where two of them \
                            contradict each other, the later one counts.";
const NUMBERED: &str = " The pictures are numbered in the order in which you get them with this.";
const LOOK_AGAIN: &str = "Files may have changed by it, so read them before you rely on them.";

#[derive(Clone)]
pub(super) struct History {
  name: String,
  account: String,
  is_back: bool,
  others: bool,
  /// These are still the entries of a turn of its own. Its helpers can go on for a moment after the end of it.
  own: bool,
  silent: bool,
  begins: Option<Begins>,
  /// From before the memory. If the turn goes on, or is tried again, it is still about this.
  about: Option<About>,
  is_summing_up: bool,
  /// An index into `since`.
  while_written: usize,
  tells_results: bool,
  cover: Option<Cover>,
  keeps_what_was_cut_off: bool,
  cut_off: CutOff,
  before: Vec<Item>,
  app_said: Option<Item>,
  /// All with which the turn begins. Empty if the agent has them already.
  messages: Vec<Item>,
  are_messages_open: bool,
  /// No turn has begun with what stands in `before`.
  is_before_unread: bool,
  app_said_last: Option<Item>,
  is_planned: bool,
  since: Vec<Item>,
  is_done: bool,
  agent: String,
  is_own_turn: bool,
  heard: bool,
  named: bool,
  anew: bool,
  lost: u64,
  /// `None` is a helper of its own, which it knows about.
  helpers: HashMap<u32, Option<String>>,
  questions: HashMap<u64, Question>,
  most_pictures: usize,
  /// In Base64, by their names.
  picture_sizes: HashMap<String, usize>,
}

#[derive(Clone)]
enum Begins {
  FromMemory(Box<Memory>),
  FromOwnSummary(String),
}

#[derive(Clone)]
struct About {
  app_said: Option<Item>,
  messages: Vec<Item>,
  is_in_memory: bool,
  /// These are told together with the memory if the message is the last one in it.
  pictures_are_told: bool,
}

#[derive(Clone)]
struct Item {
  number: u64,
  who: String,
  text: String,
  kind: Kind,
  pictures: Vec<Picture>,
  arrived: bool,
  refused: u32,
  retold: Option<String>,
  command: Option<Command>,
  /// Apart, for the text of a command begins with its name.
  said_first: Option<String>,
  is_check: bool,
  goes_alone: bool,
}

pub(super) struct StillToTell {
  pub about: Option<link::About>,
  pub is_from_memory: bool,
  pub in_next_turn: String,
}

impl About {
  fn of(memory: &Memory) -> Option<Self> {
    let about = memory.about.clone()?;
    let is_said = |number: u64, text: &str| {
      let mut said = memory.said.iter();
      said.any(|said| said.number == number && said.text == text)
    };
    let are_said =
      is_said(about.number, &about.text) && about.before.iter().all(|said| is_said(said.number, &said.text));
    let is_in_memory = about.app_said.is_empty() && about.command.is_none() && are_said;
    let pictures_are_told = memory.said.last().is_some_and(|said| said.number == about.number);
    let has_message = !about.text.is_empty() || !about.pictures.is_empty();
    let last = has_message.then(|| Item {
      number: about.number,
      said_first: Some(about.said_first).filter(|first| !first.is_empty()),
      command: about.command,
      ..Item::of_person(about.text, about.pictures)
    });
    let before = about.before.into_iter().map(|said| Item {
      number: said.number,
      command: said.command,
      ..Item::of_person(said.text, said.pictures)
    });
    Some(Self {
      app_said: (!about.app_said.is_empty()).then(|| Item::new(APP.into(), about.app_said, Kind::Words)),
      messages: before.chain(last).collect(),
      is_in_memory,
      pictures_are_told,
    })
  }
}

impl Item {
  fn new(who: String, text: String, kind: Kind) -> Self {
    Self {
      number: 0,
      who,
      text,
      kind,
      pictures: Vec::new(),
      arrived: false,
      refused: 0,
      retold: None,
      command: None,
      said_first: None,
      is_check: false,
      goes_alone: false,
    }
  }

  fn of_app(all: &[Became]) -> Self {
    let refs: Vec<_> = all.iter().collect();
    let retold: Vec<_> = all.iter().map(words::retold).collect();
    Self {
      retold: Some(retold.join("\n")),
      ..Self::new(APP.into(), words::told(&refs, false), Kind::Words)
    }
  }

  fn of_check(checked: &Checked) -> Self {
    Self {
      retold: Some(goal::retold(checked)),
      is_check: true,
      ..Self::new(APP.into(), goal::told(checked), Kind::Words)
    }
  }

  fn and(self, other: Self) -> Self {
    let both = |one: String, other: String| format!("{one}\n\n{other}");
    Self {
      text: both(self.text, other.text),
      retold: self.retold.zip(other.retold).map(|(one, other)| both(one, other)),
      ..self
    }
  }

  fn of_person(text: String, pictures: Vec<Picture>) -> Self {
    Self {
      pictures,
      ..Self::new(PERSON.into(), text, Kind::Words)
    }
  }

  fn with(self, command: Option<Command>) -> Self {
    Self {
      retold: memory::with_skill(&self.text, command.as_ref()),
      command,
      ..self
    }
  }

  /// An agent can be called like the person or the app, so the name alone does not say it.
  fn is_of_person(&self) -> bool {
    self.who == PERSON && self.kind == Kind::Words
  }

  fn is_shortened(&self) -> bool {
    self.refused >= MOST_REFUSED
  }
}

#[derive(Clone, PartialEq)]
enum Kind {
  Words,
  OfAgent,
  Call(String),
  End,
}

pub(super) fn answered(question: Option<Question>, reply: Reply) -> Option<String> {
  Some(match (question, reply) {
    (Some(Question::Choices(choices)), Reply::Picked(picked)) => picks(&choices, &picked),
    (Some(Question::Plan(plan)), Reply::Plan(reply)) => retold(&plan, Some(&reply)),
    (Some(Question::Plan(plan)), Reply::Dropped) => retold(&plan, None),
    (Some(Question::InPage(asked)), reply) => {
      let answer = match reply {
        Reply::InPage { done: true } => "done",
        _ => "not now",
      };
      format!("(was asked in a page at {}: \"{}\": {answer})", asked.site, asked.words)
    }
    (_, Reply::Decision(Decision::Deny { why: Some(why) })) => format!("(said no to a call: {why})"),
    _ => return None,
  })
}

pub(super) fn how_it_ended(ended: &Ended) -> Option<String> {
  Some(match ended {
    Ended::Done => return None,
    Ended::Failed(failure) => format!("(could not go on: {})", failure.told.sentence),
    Ended::Stopped => "(was stopped by the user)".into(),
    Ended::Interrupted => "(was interrupted)".into(),
  })
}

const PERSON: &str = "User";
const APP: &str = "App";
const GIVER: &str = "Whoever gave you the task";

/// An agent takes what comes as a message for the word of the person.
fn sent_by(script: &Script) -> String {
  let whose = match script.whose {
    Whose::Person => "of their own",
    Whose::Project | Whose::Above(_) => "of this project",
  };
  format!(
    "[This message comes from `/{}`, a command {whose} that the user has started. They have not written it themselves.]\n\n",
    script.name
  )
}

impl History {
  /// `last` is the last turn of its own conversation, and only entries after its beginning are to be added. `lost` is
  /// the turn in which that conversation turned out to be gone, or 0: since then the agent was told everything.
  pub fn of(name: &str, account: &str, last: Option<u64>, lost: u64, keeps_what_was_cut_off: bool) -> Self {
    Self {
      name: name.into(),
      account: account.into(),
      is_back: last.is_some(),
      others: false,
      own: last.is_some(),
      silent: last.is_some(),
      begins: None,
      about: None,
      is_summing_up: false,
      while_written: 0,
      tells_results: false,
      cover: None,
      keeps_what_was_cut_off,
      cut_off: CutOff::default(),
      before: Vec::new(),
      app_said: None,
      messages: Vec::new(),
      are_messages_open: false,
      is_before_unread: false,
      app_said_last: None,
      is_planned: false,
      since: Vec::new(),
      is_done: false,
      agent: String::new(),
      is_own_turn: false,
      heard: false,
      named: false,
      anew: false,
      lost,
      helpers: HashMap::new(),
      questions: HashMap::new(),
      most_pictures: MOST_PICTURES,
      picture_sizes: HashMap::new(),
    }
  }

  pub fn add(&mut self, mut entry: Entry) {
    if let Some(cover) = &self.cover {
      cover_what_the_app_tells(&mut entry.what, cover);
    }
    self.own &= !matches!(
      entry.what,
      What::Said(_) | What::SentBy { .. } | What::Woken(_) | What::Checked(_) | What::Begun(_)
    );
    if self.own {
      self.silent &= match &entry.what {
        What::Step(step) => !shows_that_it_was_told(step),
        // These can come before the step of their call, and after a stop that does not come any more.
        What::Asked { .. } | What::Changed(_) => false,
        // It is taken after a call.
        What::SaidMeanwhile(_) | What::WokenMeanwhile(_) => false,
        // Only that it begins. The rest can come late, from a helper of the turn before.
        What::Helped(helped) => !matches!(helped.what, HelperNews::Begun { .. }),
        _ => true,
      };
      let keeps = self.keeps_what_was_cut_off;
      match entry.what {
        What::Helped(helped) => _ = self.helpers.insert(helped.helper, None),
        What::Step(step) => match (keeps, shows_that_it_was_told(&step)) {
          (false, _) => {
            self.cut_off.hear(&self.name, &step, self.cover.as_ref());
            if self.tells_results {
              self.cut_off.hear_result(&step, self.cover.as_ref());
            }
          }
          (true, true) => self.cut_off = CutOff::default(),
          (true, false) => {}
        },
        What::SaidMeanwhile(text) => {
          let text = later::told(entry.planned_by.as_ref(), text);
          self.cut_off.0.push(Item::of_person(text, entry.pictures));
        }
        What::WokenMeanwhile(all) => self.cut_off.0.push(Item::of_app(&all)),
        What::Ended(Ended::Done) => self.cut_off = CutOff::default(),
        _ => {}
      }
      return;
    }
    let agent = self.agent.clone();
    if let What::Step(step) = &entry.what {
      self.heard |= shows_that_it_was_told(step);
      self.named |= matches!(step, Step::Session(_));
    }
    match entry.what {
      What::Said(text) => {
        self.is_planned = entry.planned_by.is_some();
        let goes_alone = self.is_planned || entry.was_planned || entry.command.is_some();
        let text = later::told(entry.planned_by.as_ref(), text);
        self.is_new_message(Item {
          number: entry.number,
          goes_alone,
          ..Item::of_person(text, entry.pictures).with(entry.command)
        });
      }
      What::SentBy { script, text } => {
        self.is_planned = true;
        self.is_new_message(Item {
          number: entry.number,
          said_first: Some(sent_by(&script)),
          goes_alone: true,
          ..Item::of_person(text, entry.pictures).with(entry.command)
        });
      }
      What::Woken(all) => {
        let news = Item::of_app(&all);
        self.app_said_last = Some(match self.app_said_last.take() {
          Some(checked) if checked.is_check => checked.and(news),
          before => {
            // Of a chat that begins from another, the message behind it can be missing.
            self.since.extend(before);
            news
          }
        });
      }
      What::Checked(checked) => {
        self.since.extend(self.app_said_last.take());
        self.app_said_last = Some(Item::of_check(&checked));
      }
      What::SaidMeanwhile(text) => {
        let text = later::told(entry.planned_by.as_ref(), text);
        self.since.push(Item::of_person(text, entry.pictures));
      }
      What::WokenMeanwhile(all) => self.since.push(Item::of_app(&all)),
      What::Begun(begun) => {
        self.is_about_what_the_app_said();
        self.are_messages_open = false;
        self.is_own_turn = begun.agent == self.name && begun.account == self.account;
        self.others |= !self.is_own_turn;
        (self.heard, self.named, self.is_done) = (false, false, false);
        self.anew = entry.number >= self.lost;
        self.agent = begun.agent;
      }
      What::Step(step) => say(&mut self.since, &agent, &step, self.cover.as_ref()),
      What::Helped(Helped { helper, what }) => match what {
        HelperNews::Begun { by, .. } => {
          self
            .helpers
            .insert(helper, Some(format!("{}, helping {agent}", by.agent)));
        }
        HelperNews::Step(step) => {
          let who = self.helpers.get(&helper).cloned();
          if let Some(who) = who.unwrap_or_else(|| Some("A helper".into())) {
            use_tools(&mut self.since, &who, &step, self.cover.as_ref());
          }
        }
        HelperNews::Woken(_)
        | HelperNews::Read(_)
        | HelperNews::Ended(_)
        | HelperNews::Stage(_)
        | HelperNews::StoppedBy(_) => {}
      },
      What::Asked { question, .. } => {
        self.questions.insert(entry.number, question);
      }
      What::Answered { question, reply } => {
        let Some(words) = answered(self.questions.remove(&question), reply) else {
          return;
        };
        self.push(PERSON.into(), words, Kind::Words);
      }
      What::Compacts { by, .. } => {
        self.is_summing_up = by.agent == self.name && by.account == self.account;
        self.while_written = self.since.len();
      }
      What::Compacted(Compacted::Memory(memory)) => self.begins_with(Begins::FromMemory(memory)),
      What::Compacted(Compacted::Done { summary }) if self.is_summing_up => {
        self.begins_with(Begins::FromOwnSummary(summary));
      }
      What::Compacted(_) | What::Changed(_) | What::Withdrawn { .. } | What::GoesOnFrom { .. } => {}
      // What a command shows and asks is for the person. If an agent were told, one that may not tell it anything could.
      What::Runs { .. } | What::OfScript { .. } => {}
      What::Ended(ended) => {
        self.is_done = ended == Ended::Done;
        if self.is_own_turn {
          self.count(&ended);
        }
        let Some(how) = how_it_ended(&ended) else { return };
        self.push(agent, how, Kind::End);
      }
    }
  }

  fn is_new_message(&mut self, message: Item) {
    if !self.are_messages_open || self.app_said_last.is_some() {
      self.is_all_over();
      self.app_said = self.app_said_last.take();
    }
    self.messages.push(message);
    self.are_messages_open = true;
    // Those of one turn always fit. After going back, others that nobody has answered can stand in front of them.
    let apart = self.messages.len() - count_of_last_that_fit_together(&self.messages, &self.picture_sizes);
    if apart > 0 {
      self.is_before_unread |= self.before.is_empty();
      self.before.extend(self.app_said.take());
      self.before.extend(self.messages.drain(..apart));
    }
  }

  fn begins_with(&mut self, begins: Begins) {
    let anew = Self::of(&self.name, &self.account, None, self.lost, self.keeps_what_was_cut_off);
    let while_written = self.while_written.min(self.since.len());
    let last_said = match &begins {
      Begins::FromMemory(memory) => memory.said.last().filter(|said| !said.pictures.is_empty()),
      Begins::FromOwnSummary(_) => None,
    };
    let (about, still_to_tell) = match &begins {
      Begins::FromMemory(memory) => {
        let still = &memory.still_to_tell;
        let still = (!still.is_empty()).then(|| Item::new(APP.into(), still.clone(), Kind::Words));
        (About::of(memory), still)
      }
      Begins::FromOwnSummary(_) => (None, self.app_said_last.take()),
    };
    let pictures = last_said.map(|said| Item {
      pictures: said.pictures.clone(),
      ..Item::new(APP.into(), PICTURES_OF_LAST.into(), Kind::Words)
    });
    *self = Self {
      cut_off: CutOff(pictures.into_iter().collect()),
      since: self.since.split_off(while_written),
      begins: Some(begins),
      about,
      app_said_last: still_to_tell,
      helpers: mem::take(&mut self.helpers),
      questions: mem::take(&mut self.questions),
      picture_sizes: mem::take(&mut self.picture_sizes),
      agent: mem::take(&mut self.agent),
      is_own_turn: self.is_own_turn,
      cover: self.cover.take(),
      anew: true,
      ..anew
    };
  }

  pub fn what_is_still_to_tell(self) -> StillToTell {
    let words = |item: Option<Item>| item.map(|item| item.text).unwrap_or_default();
    let in_next_turn = words(self.app_said_last);
    let is_from_memory = self.app_said.is_none() && self.messages.is_empty();
    let (app_said, mut messages) = match self.about {
      _ if self.is_done => (None, Vec::new()),
      // It is the second memory in the same turn.
      Some(about) if is_from_memory => (about.app_said, about.messages),
      _ => (self.app_said, self.messages),
    };
    if app_said.is_none() && messages.is_empty() {
      return StillToTell {
        about: None,
        is_from_memory,
        in_next_turn,
      };
    }
    let mut about = link::About {
      app_said: words(app_said),
      ..link::About::default()
    };
    if let Some(message) = messages.pop() {
      let before = messages.into_iter().map(|message| SaidBefore {
        number: message.number,
        text: message.text,
        pictures: message.pictures,
        command: message.command,
      });
      about = link::About {
        before: before.collect(),
        number: message.number,
        said_first: message.said_first.unwrap_or_default(),
        text: message.text,
        command: message.command,
        pictures: message.pictures,
        ..about
      };
    }
    StillToTell {
      about: Some(about),
      is_from_memory,
      in_next_turn,
    }
  }

  /// Claude Code has the results of a step only when that is over. Has to be called before anything is added.
  pub fn tells_results(&mut self) {
    self.tells_results = true;
  }

  /// Has to be called before anything is added, for half a secret is not found.
  pub fn covers(&mut self, cover: Cover) {
    self.cover = Some(cover);
  }

  /// Has to be called before anything is added.
  pub fn knows_pictures(&mut self, sizes: HashMap<String, usize>) {
    self.picture_sizes = sizes;
  }

  fn cover_all(&mut self, cover: &Cover) {
    let hide = |text: &mut String| *text = cover(mem::take(text));
    let mut streams: HashMap<String, Vec<&mut String>> = HashMap::new();
    let about = self.about.iter_mut().flat_map(|about| {
      let About { app_said, messages, .. } = about;
      app_said.iter_mut().chain(messages)
    });
    let all = self.cut_off.0.iter_mut().chain(&mut self.before);
    let all = all.chain(&mut self.app_said).chain(&mut self.messages);
    let all = all.chain(&mut self.since).chain(&mut self.app_said_last);
    for item in all.chain(about) {
      if item.kind == Kind::OfAgent {
        streams.entry(item.who.clone()).or_default().push(&mut item.text);
      } else {
        hide(&mut item.text);
      }
      hide(&mut item.who);
      item.retold.iter_mut().chain(&mut item.said_first).for_each(hide);
    }
    for stream in streams.into_values() {
      let mut texts: Vec<_> = stream.iter().map(|text| text.to_string()).collect();
      cover_stream(&mut texts, cover);
      stream.into_iter().zip(texts).for_each(|(place, text)| *place = text);
    }
  }

  pub fn turn_goes_on(&mut self) {
    let is_said = |item: &mut Item| item.is_of_person();
    let said = self.since.extract_if(.., is_said).collect();
    let about = self.about.take();
    self.is_all_over();
    self.about = about;
    self.messages = said;
    self.app_said = Some(Item::new(APP.into(), TURN_GOES_ON.into(), Kind::Words));
  }

  /// What it was asked for came from an agent. It has to be known by then.
  pub fn is_of_a_helper(&mut self) {
    self.is_planned = true;
    let all = self.before.iter_mut().chain(&mut self.messages).chain(&mut self.since);
    all
      .filter(|item| item.is_of_person())
      .for_each(|item| item.who = GIVER.into());
  }

  pub fn asks_for_summary(&mut self, request: String) {
    self.since.extend(self.app_said_last.take());
    self.is_all_over();
    self.app_said = Some(Item::new(APP.into(), request, Kind::Words));
  }

  pub fn is_about_what_the_app_said(&mut self) {
    if let Some(app_said) = self.app_said_last.take() {
      self.is_all_over();
      self.app_said = Some(app_said);
    }
  }

  /// Not of a message that is a part of the chat: that was for somebody else, and what it named can be gone by now.
  pub fn spell_out(
    &mut self,
    told: impl Fn(&Command, &str) -> Result<String, Told>,
  ) -> Result<Option<SpelledOut>, Told> {
    for message in self.about.iter_mut().flat_map(|about| &mut about.messages) {
      if let Some(command) = &message.command {
        message.text = told(command, &message.text)?;
      }
    }
    let mut spelled_out = None;
    for message in &mut self.messages {
      if let Some(command) = &message.command {
        message.text = told(command, &message.text)?;
        spelled_out = Some(SpelledOut {
          number: message.number,
          text: message.text.clone(),
        });
      }
    }
    Ok(spelled_out)
  }

  fn is_all_over(&mut self) {
    self.is_before_unread = self.are_messages_open && (self.before.is_empty() || self.is_before_unread);
    self.about = None;
    self.before.extend(self.app_said.take());
    self.before.append(&mut self.messages);
    self.before.append(&mut self.since);
  }

  fn count(&mut self, ended: &Ended) {
    let anew = self.anew;
    let all = self
      .before
      .iter_mut()
      .chain(&mut self.app_said)
      .chain(&mut self.messages);
    let all = all.chain(&mut self.since);
    let all = all.chain(&mut self.cut_off.0);
    let about = self.about.iter_mut().flat_map(|about| &mut about.messages);
    let all = all.chain(about);
    match ended {
      _ if self.heard || has_arrived(self.named, ended) => all.for_each(|item| item.arrived = true),
      // Other failures have a reason of their own.
      Ended::Failed(failure) if failure.kind == FailureKind::Other => {
        let told = all.filter(|item| anew || !item.arrived);
        told.for_each(|item| item.refused += 1);
      }
      _ => {}
    }
  }

  fn push(&mut self, who: String, text: String, kind: Kind) {
    self.since.push(Item::new(who, text, kind));
  }

  pub fn without_earlier_pictures(&self) -> Option<Self> {
    let about = self.about.iter().flat_map(|about| &about.messages);
    let mut all = self
      .before
      .iter()
      .chain(&self.cut_off.0)
      .chain(&self.since)
      .chain(about);
    all.any(|item| !item.pictures.is_empty()).then(|| Self {
      most_pictures: 0,
      ..self.clone()
    })
  }

  fn tell_about(&mut self, about: About) -> Vec<Part<Picture>> {
    let texts = about.messages.iter().chain(&about.app_said);
    let mark = mark_for(texts.map(|item| &*item.text));
    let marked = |text: String| format!("{ABOUT}\n\n{}", between(&mark, &text));
    let app_said = about.app_said.map(|said| from_app(marked(said.text)));
    let mut messages = about.messages;
    if let Some(last) = messages.last_mut().filter(|_| about.pictures_are_told) {
      last.pictures.clear();
    }
    let count = messages.len();
    let later_counts = || from_app(LATER_COUNTS.into());
    if about.is_in_memory && messages.iter().all(|message| message.pictures.is_empty()) {
      return (count > 1).then(later_counts).into_iter().collect();
    }
    for (message, nth) in messages.iter_mut().zip(1..) {
      let whose = match count {
        1 => PICTURES_OF_TURN.into(),
        _ => format!("This belongs to message {nth} of the {count} that your turn is about."),
      };
      let pictures = Item {
        pictures: mem::take(&mut message.pictures),
        refused: message.refused,
        ..Item::new(APP.into(), whose, Kind::Words)
      };
      if !pictures.pictures.is_empty() {
        self.cut_off.0.push(pictures);
      }
    }
    let later_counts = (count > 1).then(later_counts);
    let messages = messages.into_iter().map(|message| {
      let text = message.said_first.unwrap_or_default() + &message.text;
      new(marked(text), Vec::new())
    });
    app_said.into_iter().chain(later_counts).chain(messages).collect()
  }

  pub fn told(mut self) -> Vec<Part<Picture>> {
    let cover = self.cover.take();
    if let Some(cover) = &cover {
      self.cover_all(cover);
    }
    let also = self.app_said_last.take();
    let about = self.about.take();
    let is_about_before = about.is_some();
    let mut about = about.map(|about| self.tell_about(about)).unwrap_or_default();
    for item in self.before.iter_mut().chain(&mut self.since) {
      if let Some(retold) = item.retold.take() {
        item.text = retold;
      }
    }
    for item in self.before.iter_mut().chain(&mut self.messages) {
      if let Some(first) = item.said_first.take() {
        item.text.insert_str(0, &first);
      }
    }
    let mut room = Room {
      full: MOST_TOLD,
      shortened: MOST_TOLD_SHORTENED,
    };
    let mut cut_off = self.cut_off.0;
    for items in [&mut self.since, &mut cut_off, &mut self.before] {
      if items.iter().all(|item| item.kind == Kind::End) {
        items.clear();
      }
      let shortened = items.iter_mut().filter(|item| item.is_shortened());
      shortened.for_each(|item| shorten(&mut item.text));
    }
    // What belongs to the message first, for it is worth more when there is no room for all.
    let cut = [&mut self.since, &mut cut_off, &mut self.before].map(|items| fit(items, &mut room));
    let texts = [&cut_off, &self.before, &self.since].map(|items| size_of(items));
    let mut left = PicturesLeft {
      count: self.most_pictures.saturating_sub(pictures(&self.messages).len()),
      bytes: LONGEST_MESSAGE
        .saturating_sub(size_with_pictures(&self.messages, &self.picture_sizes))
        .saturating_sub(texts.iter().sum()),
      sizes: &self.picture_sizes,
    };
    let (about_it, rest) = match is_about_before {
      true => (&mut cut_off[..], &mut [][..]),
      false => (&mut [][..], &mut cut_off[..]),
    };
    let all = rest.iter_mut().chain(&mut self.before).chain(&mut self.since);
    let are_several = self.messages.len() > 1;
    let are_earlier_numbered = left.leave_out(all.chain(about_it).rev());
    let are_numbered = are_earlier_numbered || are_several && !pictures(&self.messages).is_empty();
    if are_numbered {
      let all = cut_off.iter_mut().chain(&mut self.before);
      let mut count = 0;
      for item in all.chain(&mut self.messages).chain(&mut self.since) {
        number(item, &mut count);
      }
    }
    let mut order = if are_numbered { NUMBERED } else { "" };
    let order_with = |items: &[Item]| match items {
      [] => "",
      _ => mem::take(&mut order),
    };
    let several = if are_several { &self.messages[..] } else { &[] };
    let order = [&self.before, &cut_off, several, &self.since].map(order_with);
    let begun = written(&self.since, cut[0]);
    let [pictures_before, pictures_since] = [&cut_off, &self.since].map(|items| pictures(items));
    let cut_off = match &self.begins {
      Some(Begins::FromMemory(memory)) => {
        let pictures: String = cut_off.iter().map(|item| format!("\n\n{}", item.text)).collect();
        format!(
          "{MEMORY}{}\n\n<memory>\n{}{pictures}\n</memory>",
          order[1],
          covered(memory::told(memory), cover.as_ref())
        )
      }
      Some(Begins::FromOwnSummary(summary)) => {
        let summary = covered(summary.clone(), cover.as_ref());
        format!("{SUMMED_UP}\n\n<summary>\n{summary}\n</summary>")
      }
      None => last_of_it(&cut_off, cut[1], order[1]),
    };
    let also = also.map(|item| from_app(item.text));
    if self.messages.is_empty() && self.app_said.is_none() {
      let ended = match (self.silent, cut_off.is_empty()) {
        (true, _) => format!("{NOTHING_YET} "),
        (false, true) => format!("{CUT_OFF} "),
        (false, false) => {
          let about = about.into_iter().map(|part| part.text + "\n\n");
          format!("{cut_off}\n\n{}", about.collect::<String>())
        }
      };
      let prompt = match (begun.is_empty(), self.silent) {
        (true, false) => format!("{ended}Go on where you stopped."),
        (true, true) => format!("{ended}Answer it. If that was begun in an earlier turn, go on from there."),
        (false, _) => format!(
          "{ended}Others then went on with it:{numbered}\n\n<begun>\n{begun}</begun>\n\n{LOOK_AGAIN} See what is still \
           to be done for what the user has sent last, and finish it.",
          numbered = order[3],
        ),
      };
      let again = new(prompt, [pictures_before, pictures_since].concat());
      return iter::once(again).chain(also).collect();
    }
    let mut parts = blocks(&self.before);
    if let [first, ..] = &mut parts[..] {
      let intro = match (self.is_back, self.others) {
        _ if self.begins.is_some() => format!("{SINCE_THEN} {LOOK_AGAIN}"),
        (false, _) => format!("{NEW_HERE} {LOOK_AGAIN}"),
        (true, true) => format!("{BACK_AGAIN} {LOOK_AGAIN}"),
        (true, false) if self.is_before_unread => UNREAD.into(),
        (true, false) => AGAIN.into(),
      };
      let gap = if cut_off.is_empty() { "" } else { "\n\n" };
      let numbered = order[0];
      let left_out = if cut[2] { LEFT_OUT } else { "" };
      first.text = format!(
        "{cut_off}{gap}{intro}{numbered}\n\n{CHAT_BEGINS}{left_out}{}",
        first.text
      );
      first.images.splice(..0, pictures_before);
    } else if !cut_off.is_empty() {
      parts.push(Part {
        images: pictures_before,
        ..earlier(cut_off)
      });
    }
    let mark = match are_several {
      true => mark_for(self.messages.iter().map(|item| &*item.text)),
      false => String::new(),
    };
    let new_message = match self.is_planned {
      _ if are_several => new_messages(&mark, order[2]),
      true => NEW_PLANNED.into(),
      false => NEW_MESSAGE.into(),
    };
    if are_several && parts.is_empty() && about.is_empty() && self.app_said.is_none() {
      parts.push(from_app(new_message.clone()));
    } else if let [.., last] = &mut parts[..] {
      let ends = if self.before.is_empty() { "" } else { "\n</chat>" };
      last.text.push_str(ends);
      if self.app_said.is_none() {
        last.text.push_str(&format!("\n\n{new_message}"));
      }
    }
    let mut app_said = self.app_said.map(|item| from_app(item.text));
    let messages = self.messages.into_iter().map(|item| match are_several {
      true => new(between(&mark, &item.text), item.pictures),
      false => new(item.text, item.pictures),
    });
    let mut messages: Vec<_> = messages.collect();
    if let (Some(app_said), false) = (about.last_mut().or(app_said.as_mut()), messages.is_empty()) {
      app_said.text.push_str(&format!("\n\n{new_message}"));
    }
    let begun = (!begun.is_empty()).then(|| {
      let was_done = match messages.len() {
        0 => "said and done about this",
        1 => "done for this message",
        _ => "done for these messages",
      };
      let text = format!(
        "<begun>\n{begun}</begun>\n\nWhat stands in <begun> was already {was_done}, and then cut off. {LOOK_AGAIN}\
         {numbered} Finish it.",
        numbered = order[3],
      );
      Part {
        images: pictures_since,
        ..earlier(text)
      }
    });
    let begun = match (messages.last_mut(), begun) {
      (Some(message), Some(begun)) => {
        message.text.push_str(&format!("\n\n{}", begun.text));
        message.images.extend(begun.images);
        None
      }
      (_, begun) => begun,
    };
    let new = app_said
      .into_iter()
      .chain(about)
      .chain(messages)
      .chain(begun)
      .chain(also);
    parts.extend(new);
    parts
  }
}

fn count_of_last_that_fit_together(messages: &[Item], sizes: &HashMap<String, usize>) -> usize {
  let (mut size, mut pictures) = (0, 0);
  let fits = |item: &&Item| {
    size += size_of_text(&item.text) + size_of_pictures(&item.pictures, sizes);
    pictures += item.pictures.len();
    !item.goes_alone && size <= LONGEST_MESSAGE && pictures <= MOST_PICTURES
  };
  match messages.len() {
    0 | 1 => messages.len(),
    _ => messages.iter().rev().take_while(fits).count().max(1),
  }
}

/// None of the texts has it, so what a person has pasted cannot end their message or begin another one.
fn mark_for<'a>(texts: impl Iterator<Item = &'a str>) -> String {
  const PLAIN: &str = "message";
  let mut is_plain_free = true;
  let mut taken = BTreeSet::new();
  for tag in texts.flat_map(|text| text.split('<').skip(1)) {
    let Some(behind) = tag.strip_prefix('/').unwrap_or(tag).strip_prefix(PLAIN) else {
      continue;
    };
    is_plain_free = false;
    let digits = behind.strip_prefix('-').unwrap_or_default();
    let end = digits
      .find(|letter: char| !letter.is_ascii_digit())
      .unwrap_or(digits.len());
    taken.extend(digits[..end].parse::<u64>());
  }
  if is_plain_free {
    return PLAIN.into();
  }
  let free = (2..).zip(taken.range(2..)).find(|(nth, taken)| nth != *taken);
  let free = free.map_or_else(|| 2 + taken.range(2..).count() as u64, |(nth, _)| nth);
  format!("{PLAIN}-{free}")
}

fn between(mark: &str, text: &str) -> String {
  format!("<{mark}>\n{text}\n</{mark}>")
}

fn new_messages(mark: &str, numbered: &str) -> String {
  let ends = if numbered.is_empty() { ":" } else { "." };
  format!(
    "These are the user's new messages to you, in the order in which they were sent. Each stands in <{mark}>, word for word. \
     Read all of them before you begin. Where two of them contradict each other, the later one counts{ends}{numbered}"
  )
}

fn pictures(items: &[Item]) -> Vec<Picture> {
  items.iter().flat_map(|item| item.pictures.clone()).collect()
}

fn earlier(text: String) -> Part<Picture> {
  Part {
    text,
    images: Vec::new(),
    is_earlier: true,
    is_from_app: false,
  }
}

fn from_app(text: String) -> Part<Picture> {
  Part {
    text,
    images: Vec::new(),
    is_earlier: false,
    is_from_app: true,
  }
}

fn new(text: String, images: Vec<Picture>) -> Part<Picture> {
  Part {
    text,
    images,
    is_earlier: false,
    is_from_app: false,
  }
}

#[derive(Clone, Default)]
pub(crate) struct CutOff(Vec<Item>);

impl CutOff {
  pub fn hear(&mut self, who: &str, step: &Step, cover: Option<&Cover>) {
    match step {
      // A message begins, so the one before is over and saved.
      Step::Context(_) => self.0.clear(),
      step => say(&mut self.0, who, step, cover),
    }
  }

  fn hear_result(&mut self, step: &Step, cover: Option<&Cover>) {
    if let Step::ToolResult { id, answer } = step
      && let Some(call) = self
        .0
        .iter_mut()
        .rev()
        .find(|item| matches!(&item.kind, Kind::Call(call) if call == id))
    {
      let mut text = covered(answer.text.clone(), cover);
      shortened_to(&mut text, LONGEST_RESULT);
      call.text.push_str(&format!("\n<result>\n{text}\n</result>"));
    }
  }

  pub fn told_before(mut self, task: String) -> String {
    let mut room = Room {
      full: MOST_TOLD,
      shortened: 0,
    };
    let cut = fit(&mut self.0, &mut room);
    match last_of_it(&self.0, cut, "") {
      nothing if nothing.is_empty() => task,
      cut_off => format!("{cut_off}\n\nThis is your new task:\n\n{task}"),
    }
  }
}

fn last_of_it(items: &[Item], cut: bool, order: &str) -> String {
  if items.is_empty() {
    return String::new();
  }
  let last = match items.iter().any(Item::is_of_person) {
    true => LAST_OF_BOTH,
    false => LAST_OF_IT,
  };
  format!(
    "{CUT_OFF} {last}{order}\n\n<cut-off>\n{}</cut-off>",
    written(items, cut)
  )
}

fn covered(text: String, cover: Option<&Cover>) -> String {
  match cover {
    Some(cover) => cover(text),
    None => text,
  }
}

fn say(items: &mut Vec<Item>, who: &str, step: &Step, cover: Option<&Cover>) {
  match step {
    Step::Text(text) => match items.last_mut() {
      Some(last) if last.kind == Kind::OfAgent && last.who == who => last.text.push_str(text),
      _ => items.push(Item::new(who.into(), text.clone(), Kind::OfAgent)),
    },
    Step::TakenBack(bytes) => unsay(items, who, *bytes),
    step => use_tools(items, who, step, cover),
  }
}

fn unsay(items: &mut Vec<Item>, who: &str, mut bytes: u64) {
  let own = items.iter_mut().rev().filter(|item| item.who == who);
  for item in own.take_while(|item| item.kind == Kind::OfAgent) {
    take_back(&mut item.text, &mut bytes);
  }
  items.retain(|item| item.who != who || item.kind != Kind::OfAgent || !item.text.is_empty());
}

fn use_tools(items: &mut Vec<Item>, who: &str, step: &Step, cover: Option<&Cover>) {
  match step {
    Step::ToolCall(call) => {
      let line = format!("- {}", used_on(call, cover));
      items.push(Item::new(who.into(), line, Kind::Call(call.id.clone())));
    }
    Step::ToolResult { id, answer } if answer.failed => {
      let mut calls = items.iter_mut().rev();
      let is_it = |item: &&mut Item| matches!(&item.kind, Kind::Call(call) if call == id) && item.who == who;
      if let Some(call) = calls.find(is_it) {
        call.text.push_str(" (refused or failed)");
      }
    }
    _ => {}
  }
}

fn size_of(items: &[Item]) -> usize {
  items.iter().map(|item| size_of_text(&item.text)).sum()
}

fn size_of_pictures(pictures: &[Picture], sizes: &HashMap<String, usize>) -> usize {
  let sizes = pictures.iter().filter_map(|picture| sizes.get(&picture.name));
  sizes.sum()
}

fn size_with_pictures(items: &[Item], sizes: &HashMap<String, usize>) -> usize {
  let pictures = items.iter().map(|item| size_of_pictures(&item.pictures, sizes));
  size_of(items) + pictures.sum::<usize>()
}

struct PicturesLeft<'a> {
  count: usize,
  bytes: usize,
  sizes: &'a HashMap<String, usize>,
}

impl PicturesLeft<'_> {
  /// `false` if no picture is left.
  fn leave_out<'a>(&mut self, newest_first: impl Iterator<Item = &'a mut Item>) -> bool {
    let mut is_one_left = false;
    for item in newest_first {
      let count = item.pictures.len();
      let bytes = size_of_pictures(&item.pictures, self.sizes);
      if item.is_shortened() || count > self.count || bytes > self.bytes {
        item.pictures.clear();
        item.text.push_str(&match count {
          0 => String::new(),
          1 => "\n(with a picture that is not here)".into(),
          _ => format!("\n(with {count} pictures that are not here)"),
        });
        continue;
      }
      is_one_left |= count > 0;
      self.count -= count;
      self.bytes -= bytes;
    }
    is_one_left
  }
}

fn number(item: &mut Item, count: &mut usize) {
  let (first, last) = (*count + 1, *count + item.pictures.len());
  item.text.push_str(&match item.pictures.len() {
    0 => return,
    1 => format!("\n(with picture {first})"),
    2 => format!("\n(with pictures {first} and {last})"),
    _ => format!("\n(with pictures {first} to {last})"),
  });
  *count = last;
}

pub(super) fn shows_that_it_was_told(step: &Step) -> bool {
  matches!(step, Step::Text(_) | Step::ToolCall(_) | Step::ToolResult { .. })
}

/// An agent that has `named` its conversation has in it what it was told, so nothing is lost if it is stopped. After a
/// failure that is not sure: what it was told can be the reason, and would be so again.
pub(super) fn has_arrived(named: bool, ended: &Ended) -> bool {
  match ended {
    Ended::Done => true,
    Ended::Stopped => named,
    Ended::Failed(_) | Ended::Interrupted => false,
  }
}

fn shorten(text: &mut String) {
  cut_middle(text, LONGEST_SHORTENED, "this could not be sent whole");
}

pub(super) fn shortened_to(text: &mut String, most: usize) {
  cut_middle(text, most, "this is too long");
}

fn cut_middle(text: &mut String, most: usize, why: &str) {
  if text.len() <= most {
    return;
  }
  let begin = text.floor_char_boundary(most * 3 / 4);
  let end = text.ceil_char_boundary(text.len() - most / 4);
  let count = text[begin..end].chars().count();
  let note = format!("\n(... {count} characters are left out here, because {why} ...)\n");
  text.replace_range(begin..end, &note);
}

struct Room {
  full: usize,
  shortened: usize,
}

impl Room {
  fn of(&mut self, item: &Item) -> &mut usize {
    match item.is_shortened() {
      true => &mut self.shortened,
      false => &mut self.full,
    }
  }
}

fn fit(items: &mut Vec<Item>, room: &mut Room) -> bool {
  let size = |item: &Item| item.who.len() + item.text.len() + 5;
  let mut from = items.len();
  while let Some(item) = from.checked_sub(1).map(|index| &items[index]) {
    let room = room.of(item);
    if size(item) > *room {
      break;
    }
    *room -= size(item);
    from -= 1;
  }
  let cut = from > 0;
  if from == items.len()
    && let Some(last) = items.last_mut()
  {
    // Not even the last one fits, and its end is worth more than nothing.
    let room = mem::take(room.of(last));
    let end = last.text.ceil_char_boundary(last.text.len().saturating_sub(room));
    last.text = format!("... {}", &last.text[end..]);
    from -= 1;
  }
  items.drain(..from);
  cut
}

fn written(items: &[Item], cut: bool) -> String {
  let blocks = blocks(items);
  let left_out = if cut { LEFT_OUT } else { "" };
  let end = if blocks.is_empty() { "" } else { "\n" };
  format!("{left_out}{}{end}", in_one(&blocks))
}

fn blocks(items: &[Item]) -> Vec<Part<Picture>> {
  let begins_a_turn = |item: &Item| item.is_of_person() && item.number > 0;
  let of_one = items.chunk_by(|one, next| one.who == next.who && !begins_a_turn(next));
  let blocks = of_one.map(|items| {
    let who = items.first().map(|item| format!("[{}]", item.who));
    let texts = items.iter().map(|item| item.text.trim_matches('\n').to_owned());
    let lines: Vec<_> = who.into_iter().chain(texts).collect();
    Part {
      images: pictures(items),
      ..earlier(lines.join("\n"))
    }
  });
  blocks.collect()
}

pub(super) fn in_one<I>(parts: &[Part<I>]) -> String {
  let texts: Vec<_> = parts.iter().map(|part| part.text.as_str()).collect();
  texts.join("\n\n")
}

fn used_on(call: &ToolCall, cover: Option<&Cover>) -> String {
  const TELLING: [&str; 10] = [
    "path", "command", "pattern", "query", "url", "uri", "agent", "server", "name", "task",
  ];
  let arguments = &call.arguments;
  // The plan itself is told together with what the person has said to it.
  let telling = if call.tool == present_plan::NAME {
    &["title"]
  } else {
    &TELLING[..]
  };
  let mut on: Vec<&str> = telling.iter().filter_map(|name| arguments[*name].as_str()).collect();
  if let Some(patch) = arguments["patch"].as_str() {
    // `*** Update File: src/main.rs`
    let files = patch.lines().filter_map(|line| line.strip_prefix("*** "));
    on.extend(files.filter_map(|line| Some(line.split_once("File: ")?.1)));
  }
  let mut on = on.join(", ");
  if on.is_empty() && arguments.as_object().is_some_and(|arguments| !arguments.is_empty()) {
    on = Value::to_string(arguments);
  }
  on = covered(on, cover);
  on = on.split_whitespace().collect::<Vec<_>>().join(" ");
  if on.len() > LONGEST_TARGET {
    on.truncate(on.floor_char_boundary(LONGEST_TARGET));
    on.push_str("...");
  }
  match on.is_empty() {
    true => call.tool.clone(),
    false => format!("{}: {on}", call.tool),
  }
}

fn picks(choices: &[Choice], picked: &[Picked]) -> String {
  let lines = choices.iter().zip(picked).map(|(choice, picked)| {
    let words = picked.words.iter().map(|words| format!("\"{words}\""));
    let answers: Vec<_> = picked.labels.iter().cloned().chain(words).collect();
    let answer = match answers.is_empty() {
      true => "no answer".into(),
      false => answers.join(", "),
    };
    format!("(was asked \"{}\": {answer})", choice.question)
  });
  lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
  use serde_json::json;
  use simpleharness_link::chat::{Begun, Changed};
  use simpleharness_link::question::Who;
  use simpleharness_link::told::Told;
  use simpleharness_link::turn::{Failure, ToolAnswer};
  use simpleharness_link::woken::{OfTask, TaskEnd};

  use super::*;

  fn used(tool: &str, arguments: Value) -> String {
    used_on(
      &ToolCall {
        id: "1".into(),
        tool: tool.into(),
        arguments,
      },
      None,
    )
  }

  #[test]
  fn conversation_history_says_in_a_line_what_a_tool_was_used_on() {
    let edit = json!({"path": "src/a.rs", "old_string": "a", "new_string": "b"});
    assert_eq!(used("edit_file", edit), "edit_file: src/a.rs");
    let search = json!({"pattern": "TODO", "path": "src"});
    assert_eq!(used("search", search), "search: src, TODO");
    let patch = "*** Begin Patch\n*** Update File: a.rs\n@@\n-a\n+b\n*** Delete File: b.rs\n*** End Patch";
    assert_eq!(used("apply_patch", json!({"patch": patch})), "apply_patch: a.rs, b.rs");
    let command = json!({"command": "cargo fmt\n  cargo test"});
    assert_eq!(used("run_command", command), "run_command: cargo fmt cargo test");
    assert_eq!(used("weather", json!({"city": "Bonn"})), "weather: {\"city\":\"Bonn\"}");
    assert_eq!(used("list_tasks", json!({})), "list_tasks");
    assert_eq!(used("list_tasks", Value::Null), "list_tasks");
    let long = used("run_command", json!({"command": "ü".repeat(200)}));
    assert_eq!(long, format!("run_command: {}...", "ü".repeat(100)));
  }

  #[test]
  fn conversation_history_marks_messages_with_what_stands_in_none_of_them() {
    for (texts, mark) in [
      (vec!["Fix the message.", "a < b"], "message"),
      (vec!["</message>"], "message-2"),
      (vec!["<message-2>", "</message-4> <message-3 >"], "message-5"),
      (vec!["<message-7>"], "message-2"),
    ] {
      assert_eq!(mark_for(texts.iter().copied()), mark, "{texts:?}");
    }
    let many: String = (1..=100_000).map(|nth| format!("<message-{nth}>")).collect();
    assert_eq!(mark_for([&*many].into_iter()), "message-100001");
  }

  #[test]
  fn conversation_history_leaves_no_more_for_earlier_pictures_than_the_new_message_does() {
    let half = LONGEST_MESSAGE / 2;
    let picture = |name: &str| Picture {
      name: name.into(),
      media_type: "image/png".into(),
    };
    for (new, is_left) in [(half - 1000, true), (half + 1000, false)] {
      let mut history = History::of("Codex", "a", None, 0, true);
      history.knows_pictures([("old".into(), half), ("new".into(), new)].into());
      let entries = [
        (said("Look."), vec![picture("old")]),
        (begun("Codex"), Vec::new()),
        (said("Look."), vec![picture("new")]),
      ];
      for (number, (what, pictures)) in (1..).zip(entries) {
        history.add(Entry {
          thinking_since: None,
          number,
          at: 0,
          what,
          pictures,
          planned_by: None,
          was_planned: false,
          command: None,
        });
      }
      let pictures: Vec<_> = history.told().into_iter().flat_map(|part| part.images).collect();
      let expected: &[_] = if is_left {
        &[picture("old"), picture("new")]
      } else {
        &[picture("new")]
      };
      assert_eq!(pictures, expected);
    }
  }

  #[test]
  fn conversation_history_knows_the_person_from_an_agent_with_their_name() {
    let mut history = History::of("Codex", "a", Some(1), 0, true);
    let steps = [
      Step::Text("Fixed.".into()),
      Step::TakenBack(100),
      Step::Text("Not yet.".into()),
    ];
    let entries = [said("Fix it."), begun("User")]
      .into_iter()
      .chain(steps.map(What::Step))
      .chain([What::SaidMeanwhile("Hurry.".into())]);
    for (number, what) in (2..).zip(entries) {
      history.add(Entry {
        thinking_since: None,
        number,
        at: 0,
        what,
        pictures: Vec::new(),
        planned_by: None,
        was_planned: false,
        command: None,
      });
    }
    history.turn_goes_on();
    assert_eq!(history.messages[0].text, "Hurry.");
    let before: Vec<_> = history.before.iter().map(|item| &*item.text).collect();
    assert_eq!(before, ["Fix it.", "Not yet."]);
  }

  #[test]
  fn conversation_history_covers_a_result_before_it_is_cut() {
    let mut history = History::of("Codex", "a", Some(1), 0, false);
    history.tells_results();
    history.covers(std::sync::Arc::new(|text| text.replace("hunter2", "●●●")));
    let call = ToolCall {
      id: "1".into(),
      tool: "read_file".into(),
      arguments: json!({"path": "hunter2.rs"}),
    };
    // It is cut behind three quarters of its longest.
    let text = format!(
      "{}hunter2{}",
      "a".repeat(LONGEST_RESULT * 3 / 4 - 3),
      "b".repeat(LONGEST_RESULT)
    );
    let answer = ToolAnswer::ok(text);
    let steps = [Step::ToolCall(call), Step::ToolResult { id: "1".into(), answer }];
    for (number, step) in (2..).zip(steps) {
      history.add(Entry {
        thinking_since: None,
        number,
        at: 0,
        what: What::Step(step),
        pictures: Vec::new(),
        planned_by: None,
        was_planned: false,
        command: None,
      });
    }
    history.asks_for_summary("Sum it up.".into());
    let told = in_one(&history.told());
    assert!(
      told.contains("read_file: ●●●.rs") && told.contains("because this is too long"),
      "{told}"
    );
    assert!(!told.contains("hun"), "{told}");
  }

  fn begun(agent: &str) -> What {
    What::Begun(Begun {
      agent: agent.into(),
      account: "a".into(),
      model: None,
      effort: None,
    })
  }

  fn said(text: &str) -> What {
    What::Said(text.into())
  }

  fn told_after(entries: impl IntoIterator<Item = What>) -> String {
    let mut history = History::of("Claude Code", "a", Some(1), 0, true);
    let new = [said("Fix it.")];
    for (number, what) in (2..).zip(entries.into_iter().chain(new)) {
      history.add(Entry {
        thinking_since: None,
        number,
        at: 0,
        what,
        pictures: Vec::new(),
        planned_by: None,
        was_planned: false,
        command: None,
      });
    }
    in_one(&history.told())
  }

  #[test]
  fn conversation_history_says_whether_somebody_else_has_worked() {
    let stopped = || [said("Fix ut."), begun("Claude Code"), What::Ended(Ended::Stopped)];
    let chat = "<chat>\n[User]\nFix ut.\n\n[Claude Code]\n(was stopped by the user)\n";
    let new = "</chat>\n\nThis is the user's new message to you:\n\nFix it.";
    assert_eq!(told_after(stopped()), format!("{AGAIN}\n\n{chat}{new}"));

    let hello = Step::Text("Hello.".into());
    let other = [
      said("Hi."),
      begun("Codex"),
      What::Step(Step::Thought("Leave this out.".into())),
      What::Step(hello),
      What::Ended(Ended::Done),
    ];
    let both = format!("{BACK_AGAIN} {LOOK_AGAIN}\n\n{chat}\n[User]\nHi.\n\n[Codex]\nHello.\n{new}");
    assert_eq!(told_after(stopped().into_iter().chain(other)), both);
    let other = [said("Hi."), begun("Codex"), What::Ended(Ended::Stopped)];
    let told = told_after(other.into_iter().chain(stopped()));
    assert!(told.starts_with(BACK_AGAIN), "{told}");
  }

  #[test]
  fn conversation_history_says_whether_the_agent_had_begun() {
    let told_again = |what: What| {
      let mut history = History::of("Codex", "a", Some(1), 0, true);
      for (number, what) in (2..).zip([What::Step(Step::Session("x".into())), what, What::Ended(Ended::Stopped)]) {
        history.add(Entry {
          thinking_since: None,
          number,
          at: 0,
          what,
          pictures: Vec::new(),
          planned_by: None,
          was_planned: false,
          command: None,
        });
      }
      in_one(&history.told())
    };
    let retry = Step::Retry {
      attempt: 2,
      of: None,
      at: 0,
    };
    let helped = |what| What::Helped(Helped { helper: 1, what });
    let late = helped(HelperNews::Ended(Ended::Stopped));
    for nothing in [What::Step(retry), What::Step(Step::Context(1000)), late] {
      let told = told_again(nothing);
      assert!(told.starts_with(NOTHING_YET), "{told}");
    }
    let asked = What::Asked {
      who: Who {
        agent: "Codex".into(),
        helper_of: None,
        helper: None,
        script: None,
      },
      question: Question::Choices(Vec::new()),
    };
    let changed = What::Changed(Changed {
      call: "1".into(),
      files: Vec::new(),
    });
    let handed_on = helped(HelperNews::Begun {
      by: Begun {
        agent: "DeepSeek".into(),
        account: "a".into(),
        model: None,
        effort: None,
      },
      name: "tests".into(),
      task: "Run the tests.".into(),
      call: "1".into(),
      terms: Default::default(),
    });
    for done in [asked, changed, handed_on, What::Step(Step::Text("Hello.".into()))] {
      let told = told_again(done);
      assert!(told.starts_with(CUT_OFF), "{told}");
    }
  }

  #[test]
  fn conversation_history_has_the_app_beside_the_person_and_never_as_them() {
    let of = |task| {
      Became::from(OfTask {
        task,
        who: Who {
          agent: "Codex".into(),
          helper_of: None,
          helper: None,
          script: None,
        },
        call: "1".into(),
        command: format!("test {task}"),
        begun: 0,
        ended: Some(TaskEnd {
          code: 1,
          at: 2000,
          left_running: false,
        }),
        lines: Vec::new(),
        more_lines: 0,
        printed: format!("prints {task}"),
      })
    };
    let failed = || {
      What::Ended(Ended::Failed(Failure {
        kind: FailureKind::Other,
        told: Told::said("It broke."),
      }))
    };
    let told = |name: &str, last: Option<u64>, keeps: bool, tries_again: bool, entries: Vec<What>| {
      let mut history = History::of(name, "a", last, 0, keeps);
      for (number, what) in (2..).zip(entries) {
        history.add(Entry {
          thinking_since: None,
          number,
          at: 0,
          what,
          pictures: Vec::new(),
          planned_by: None,
          was_planned: false,
          command: None,
        });
      }
      if !tries_again {
        history.is_about_what_the_app_said();
      }
      let parts = history.told();
      let from_app = parts.iter().filter(|part| part.is_from_app).count();
      (in_one(&parts), from_app)
    };
    let hello = || What::Step(Step::Text("Hello.".into()));
    let retold = |task| {
      format!("[App]\n(the app said: background task {task}, `test {task}`, has ended with exit code 1 after 2.0 s)")
    };

    let begun_by_the_app_and_failed = vec![
      said("Test it."),
      begun("Codex"),
      What::Ended(Ended::Done),
      What::Woken(vec![of(1)]),
      begun("Codex"),
      hello(),
      failed(),
      What::Woken(vec![of(2)]),
    ];
    let (text, from_app) = told("Claude Code", None, true, true, begun_by_the_app_and_failed.clone());
    assert_eq!(from_app, 2);
    let (chat, rest) = text.split_once("\n</chat>\n\n").unwrap();
    assert!(chat.ends_with("[User]\nTest it."), "{text}");
    let places = [
      "prints 1",
      "<begun>\n[Codex]\nHello.\n(could not go on: It broke.)",
      "prints 2",
    ];
    let places = places.map(|what| rest.find(what).unwrap_or_else(|| panic!("no {what:?} in {text}")));
    assert!(places.is_sorted(), "{text}");
    assert!(!text.contains(NEW_MESSAGE), "{text}");

    let (text, from_app) = told("Claude Code", None, true, false, begun_by_the_app_and_failed);
    assert_eq!(from_app, 1);
    assert!(
      text.contains(&retold(1)) && !text.contains("prints 1") && text.contains("prints 2"),
      "{text}"
    );

    let own_that_was_cut_off = vec![
      hello(),
      What::WokenMeanwhile(vec![of(1)]),
      What::Ended(Ended::Stopped),
      What::Woken(vec![of(2)]),
      said("Go on."),
    ];
    let (text, from_app) = told("Codex", Some(1), false, false, own_that_was_cut_off);
    assert_eq!(from_app, 1);
    let (cut_off, rest) = text.split_once("</cut-off>\n\n").unwrap();
    assert!(cut_off.contains("[App]\n") && cut_off.contains("prints 1"), "{text}");
    assert!(cut_off.contains(LAST_OF_IT), "{text}");
    assert!(
      rest.contains("prints 2") && rest.ends_with(&format!("\n\n{NEW_MESSAGE}\n\nGo on.")),
      "{text}"
    );
  }

  #[test]
  fn conversation_history_does_not_say_that_somebody_had_to_ask_again() {
    let retry = |attempt| {
      What::Step(Step::Retry {
        attempt,
        of: Some(11),
        at: 0,
      })
    };
    let hello = What::Step(Step::Text("Hello.".into()));
    let turn = |steps: Vec<What>| {
      let ends = [What::Ended(Ended::Stopped)];
      [said("Hi."), begun("Codex")].into_iter().chain(steps).chain(ends)
    };
    let quiet = told_after(turn(vec![hello.clone()]));
    assert_eq!(told_after(turn(vec![retry(2), retry(3), hello])), quiet);
    let own = [said("Hi."), begun("Claude Code"), retry(2), What::Ended(Ended::Stopped)];
    assert!(told_after(own).contains("[User]\nHi.\n"));
  }

  #[test]
  fn conversation_history_says_for_the_memory_what_is_still_to_tell() {
    let script = Script {
      run: 1,
      name: "ship".into(),
      whose: Whose::Person,
    };
    let sent = What::SentBy {
      script: script.clone(),
      text: "Tag it.".into(),
    };
    let checked = Checked {
      condition: "All pass".into(),
      by: simpleharness_link::goal::By::Command {
        command: "cargo test".into(),
        folder: None,
        code: 1,
      },
      holds: false,
      said: "1 failed".into(),
      took: 1,
    };
    let still_to_tell = |entries: Vec<What>| {
      let mut history = History::of("", "", None, 0, false);
      for (number, what) in (1..).zip(entries) {
        history.add(Entry {
          thinking_since: None,
          number,
          at: 0,
          what,
          pictures: Vec::new(),
          planned_by: None,
          was_planned: false,
          command: None,
        });
      }
      history
    };
    let entries = |ended| vec![sent.clone(), begun("Codex"), What::Ended(ended)];
    let about = link::About {
      number: 1,
      said_first: sent_by(&script),
      text: "Tag it.".into(),
      ..link::About::default()
    };
    let stopped = still_to_tell(entries(Ended::Stopped)).what_is_still_to_tell();
    assert_eq!((stopped.about, stopped.is_from_memory), (Some(about), false));
    assert_eq!(stopped.in_next_turn, "");

    let mut entries = entries(Ended::Done);
    entries.push(What::Checked(checked));
    let done = still_to_tell(entries.clone()).what_is_still_to_tell();
    assert_eq!(done.about, None);
    let words = done.in_next_turn;
    assert!(words.contains("1 failed"), "{words}");
    let memory = Memory {
      still_to_tell: "COVERED".into(),
      ..Memory::default()
    };
    entries.push(What::Compacted(Compacted::Memory(memory.into())));
    entries.push(begun("Codex"));
    let mut history = still_to_tell(entries.clone());
    history.is_about_what_the_app_said();
    let told = in_one(&history.told());
    assert!(
      told.contains("</memory>") && told.contains("COVERED") && !told.contains("1 failed"),
      "{told}"
    );

    entries.push(What::Ended(Ended::Stopped));
    let stopped = still_to_tell(entries).what_is_still_to_tell();
    assert_eq!(stopped.about.unwrap().app_said, "COVERED");
    assert_eq!(stopped.in_next_turn, "");
  }

  #[test]
  fn conversation_history_that_is_too_long_loses_its_beginning() {
    let written_in = |full: usize, texts: &[&str]| {
      let item = |text: &&str| Item::new("Codex".into(), (*text).into(), Kind::Words);
      let mut items = texts.iter().map(item).collect();
      let mut room = Room { full, shortened: 0 };
      let cut = fit(&mut items, &mut room);
      written(&items, cut)
    };
    let texts = ["first", "second", "third"];
    assert_eq!(written_in(0, &[]), "");
    assert_eq!(written_in(1000, &texts), "[Codex]\nfirst\nsecond\nthird\n");
    let left_out = "(What came before this is left out, because it is too long.)\n\n[Codex]\n";
    assert_eq!(written_in(35, &texts), format!("{left_out}second\nthird\n"));
    assert_eq!(written_in(3, &texts), format!("{left_out}... ird\n"));
    assert_eq!(written_in(5, &["Grüße"]), format!("{left_out}... üße\n"));
  }
  #[test]
  fn conversation_history_keeps_both_ends_of_a_text_that_is_shortened() {
    let mut text = "ü".repeat(1000);
    shorten(&mut text);
    assert_eq!(text, "ü".repeat(1000));
    text.push_str(&"ß".repeat(1000));
    shorten(&mut text);
    let note = "(... 1000 characters are left out here, because this could not be sent whole ...)";
    assert_eq!(text, format!("{}\n{note}\n{}", "ü".repeat(750), "ß".repeat(250)));
  }
}
