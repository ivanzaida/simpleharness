use std::sync::{Arc, Weak};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{Begun, ChatId, Outcome, Suggestion, SuggestionStage, What};
use simpleharness_link::turn::{Step, Usage};
use tokio_util::sync::CancellationToken;

use super::database::{json, sql};
use super::shared::{Shared, State, since_1970};
use super::{Chat, ChatError};
use crate::clock::Clock;
use crate::times::millis;

mod request;

pub(crate) const TABLES: &str = "
  CREATE TABLE chat_suggestions (
    chat INTEGER PRIMARY KEY REFERENCES chats ON DELETE CASCADE,
    -- JSON: the last reply with what was suggested behind it, whether only the end of the chat is sent, and the tokens of all requests.
    suggestion TEXT NOT NULL
  ) STRICT;
";

/// After it the model would read the whole chat anew.
const LONGEST_IN_CACHE: u64 = 10 * 60 * 1000;
const FEWEST_REPLIES: u32 = 2;
const MOST_WITHOUT_A_NUMBER: u32 = 3;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Kept {
  reply: Option<LastReply>,
  /// Chats from before asked for nothing any more then.
  #[serde(alias = "asks_no_more")]
  only_the_end: bool,
  /// Of the last requests that had the whole chat: whether that came from the cache, nobody knows.
  without_a_number: u32,
  spent: Spent,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct LastReply {
  number: u64,
  at: u64,
  by: Begun,
  from_cache: bool,
  /// An agent can sum up in the middle of its turn, and an edit can take a summary away. So it cannot be found out later.
  #[serde(default)]
  offered_history: bool,
  is_asked: bool,
  words: Option<String>,
  /// What [`Around::count_of_hidden`] said at its end. A runner that has begun since counts anew.
  #[serde(skip)]
  hidden: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spent {
  pub requests: u32,
  pub input: u64,
  pub cached_input: u64,
  pub output: u64,
}

#[derive(Clone)]
pub(super) struct ToSave {
  version: u64,
  kept: Kept,
}

#[derive(Default)]
pub(super) struct Own {
  kept: Kept,
  on_its_way: Option<CancellationToken>,
  from_cache: bool,
  offered_history: bool,
  hidden: Option<u64>,
  version: u64,
  saved: u64,
  /// `None` once the chat is gone.
  clock: Option<Arc<dyn Clock>>,
}

/// Dropping it ends the request.
pub struct SuggestionDue {
  chat: Weak<Shared>,
  reply: u64,
  from_cache: bool,
  pub offered_history: bool,
  hidden: u64,
  pub by: Begun,
  stop: CancellationToken,
  clock: Arc<dyn Clock>,
}

impl Drop for SuggestionDue {
  fn drop(&mut self) {
    self.stop.cancel();
    if let Some(chat) = self.chat.upgrade() {
      chat.change(State::suggestion_is_over);
    }
  }
}

impl SuggestionDue {
  pub fn stop(&self) -> CancellationToken {
    self.stop.clone()
  }
}

#[derive(Default)]
struct Came {
  words: Option<String>,
  used: Option<Usage>,
  had_whole_chat: bool,
  was_sent: bool,
}

impl Own {
  pub fn new(kept: Option<Kept>, clock: Arc<dyn Clock>) -> Self {
    Self {
      kept: kept.unwrap_or_default(),
      clock: Some(clock),
      ..Self::default()
    }
  }

  pub fn clear(&mut self) {
    self.stops();
    *self = Self::default();
  }

  pub fn version(&self) -> u64 {
    self.version
  }

  pub fn is_saved(&self) -> bool {
    self.saved >= self.version
  }

  pub fn to_save(&self) -> Option<ToSave> {
    (!self.is_saved()).then(|| ToSave {
      version: self.version,
      kept: self.kept.clone(),
    })
  }

  pub fn was_saved(&mut self, saved: &ToSave) {
    self.saved = saved.version;
  }

  fn now(&self) -> u64 {
    self
      .clock
      .as_ref()
      .map_or_else(since_1970, |clock| millis(clock.now().timestamp()))
  }

  /// `false` if none was on its way.
  fn stops(&mut self) -> bool {
    let Some(stop) = self.on_its_way.take() else {
      return false;
    };
    stop.cancel();
    self.version += 1;
    true
  }

  fn goes(&mut self) {
    self.stops();
    if self.kept.reply.take().is_some() {
      self.version += 1;
    }
  }

  fn shown(&self) -> Option<Suggestion> {
    let reply = self.kept.reply.as_ref()?;
    let stage = match &reply.words {
      Some(words) => SuggestionStage::Words(words.clone()),
      None if self.on_its_way.is_some() => SuggestionStage::OnItsWay,
      None if reply.is_asked || reply.hidden.is_none() => return None,
      None => SuggestionStage::Wanted,
    };
    Some(Suggestion {
      reply: reply.number,
      stage,
    })
  }
}

impl State {
  pub fn suggestion_goes(&mut self) {
    self.suggestion.goes();
    self.save_suggestion();
  }

  pub fn suggestion_stops(&mut self) {
    if self.suggestion.stops() {
      self.save_suggestion();
    }
  }

  fn suggestion_is_over(&mut self) {
    let on_its_way = self.suggestion.on_its_way.as_ref();
    if on_its_way.is_some_and(CancellationToken::is_cancelled) {
      self.suggestion_stops();
    }
  }

  fn save_suggestion(&mut self) {
    if !self.suggestion.is_saved() {
      self.save_queue();
    }
  }

  pub fn suggestion_hears_of_turn(&mut self) {
    self.suggestion.from_cache = false;
    self.suggestion_goes();
  }

  /// Also of an agent that goes on in its turn from a memory: what came from the cache before says nothing about that.
  pub fn suggestion_hears_of_beginning(&mut self, offers_history: bool) {
    self.suggestion.from_cache = false;
    self.suggestion.offered_history = offers_history;
  }

  pub fn suggestion_hears(&mut self, what: &What) {
    match what {
      What::Step(Step::Usage(used)) => self.suggestion.from_cache |= used.cached_input > 0,
      What::Runs { .. } => self.suggestion_goes(),
      _ => {}
    }
  }

  pub fn suggestion_hears_of_hidden(&mut self, count: Option<u64>) {
    self.suggestion.hidden = count;
  }

  pub fn suggestion_hears_of_reply(&mut self, by: Begun) {
    if self.gone {
      return;
    }
    let own = &mut self.suggestion;
    own.kept.reply = Some(LastReply {
      number: self.ended,
      at: own.now(),
      by,
      from_cache: own.from_cache,
      offered_history: own.offered_history,
      is_asked: false,
      words: None,
      hidden: own.hidden.take(),
    });
    own.version += 1;
    self.save_suggestion();
  }

  pub fn is_quiet_for_suggestion(&self) -> bool {
    !self.gone
      && !self.is_answering()
      && !self.goes_back
      && self.trouble.is_none()
      && self.outcome == Some(Outcome::Done)
      && !self.has_helpers()
      && !self.asks_the_person()
      && self.runs.is_empty()
      && self.queue.is_empty()
      && !self.wakes_next()
      && !self.goal.is_at_work()
  }

  pub fn suggestion(&self) -> Option<Suggestion> {
    self.suggestion.shown().filter(|_| self.is_quiet_for_suggestion())
  }

  fn begins_suggestion(&mut self, chat: Weak<Shared>, reply: u64, replies: u32) -> Option<SuggestionDue> {
    if !self.is_quiet_for_suggestion() {
      return None;
    }
    let own = &mut self.suggestion;
    let now = own.now();
    let clock = own.clock.clone()?;
    let last = own.kept.reply.as_mut()?;
    let hidden = last.hidden?;
    if last.number != reply || last.is_asked {
      return None;
    }
    last.is_asked = true;
    own.version += 1;
    let is_in_cache = last.from_cache && now.saturating_sub(last.at) <= LONGEST_IN_CACHE;
    let due = (replies >= FEWEST_REPLIES).then(|| SuggestionDue {
      chat,
      reply,
      from_cache: is_in_cache && !own.kept.only_the_end,
      offered_history: last.offered_history,
      hidden,
      by: last.by.clone(),
      stop: CancellationToken::new(),
      clock,
    });
    own.on_its_way = due.as_ref().map(SuggestionDue::stop);
    self.save_suggestion();
    due
  }

  fn suggestion_came(&mut self, due: &SuggestionDue, came: Came) {
    if self.gone {
      return;
    }
    let own = &mut self.suggestion;
    if came.was_sent {
      own.kept.spent.requests += 1;
      own.version += 1;
    }
    if let Some(used) = &came.used {
      let spent = &mut own.kept.spent;
      spent.input += used.input;
      spent.cached_input += used.cached_input;
      spent.output += used.output;
    }
    if came.was_sent && came.had_whole_chat {
      let kept = &mut own.kept;
      kept.without_a_number = came.used.as_ref().map_or(kept.without_a_number + 1, |_| 0);
      let is_dear = came
        .used
        .as_ref()
        .is_some_and(|used| used.cached_input * 2 < used.input);
      kept.only_the_end |= is_dear || kept.without_a_number >= MOST_WITHOUT_A_NUMBER;
    }
    let is_wanted = !due.stop.is_cancelled();
    if let Some(last) = own
      .kept
      .reply
      .as_mut()
      .filter(|last| is_wanted && last.number == due.reply)
    {
      last.words = came.words;
      own.on_its_way = None;
      own.version += 1;
    }
    self.save_suggestion();
  }
}

impl Chat {
  /// `None` if there is something against it. It is asked for only once for each reply, whatever comes of it.
  pub async fn begins_suggestion(&self, reply: u64) -> Result<Option<SuggestionDue>, ChatError> {
    self.shared.all_saved().await;
    let chat = self.id();
    let replies = self.shared.store.read(move |look| replies(look, chat)).await?;
    let shared = Arc::downgrade(&self.shared);
    Ok(
      self
        .shared
        .change(|state| state.begins_suggestion(shared, reply, replies)),
    )
  }

  pub fn stops_suggestion(&self) {
    self.shared.change(State::suggestion_stops);
  }

  pub fn suggestion(&self) -> Option<Suggestion> {
    self.shared.state().suggestion()
  }

  pub fn spent_on_suggestions(&self) -> Spent {
    self.shared.state().suggestion.kept.spent
  }

  /// A reply that nobody has asked for yet can still get one if the person wants them again.
  pub(super) fn forgets_suggestion(&self) {
    self.shared.change(|state| {
      state.suggestion_stops();
      if let Some(last) = &mut state.suggestion.kept.reply
        && last.words.take().is_some()
      {
        state.suggestion.version += 1;
        state.save_suggestion();
      }
    });
  }
}

fn replies(look: &Connection, chat: ChatId) -> rusqlite::Result<u32> {
  let count = "SELECT count(*) FROM (
    SELECT 1 FROM chat_entries WHERE chat = ?1 AND instr(entry, '\"ended\":\"done\"')
      AND entry ->> '$.what.ended' = 'done' LIMIT ?2
  )";
  look.query_row(count, params![sql(chat), FEWEST_REPLIES], |row| row.get(0))
}

pub(super) fn save(change: &Transaction, chat: ChatId, new: &ToSave) -> rusqlite::Result<()> {
  let save = "INSERT OR REPLACE INTO chat_suggestions VALUES (?, ?)";
  change.execute(save, params![sql(chat), json(&new.kept)?])?;
  Ok(())
}

pub(super) fn forget_words(change: &Transaction) -> rusqlite::Result<()> {
  let forget = "UPDATE chat_suggestions SET suggestion = json_set(suggestion, '$.reply.words', NULL)
                WHERE suggestion ->> '$.reply.words' IS NOT NULL";
  change.execute(forget, []).map(drop)
}

/// After a crash the chat can have gone back without this having heard of it.
pub(super) fn find(look: &Connection, chat: ChatId) -> rusqlite::Result<Option<Kept>> {
  let find = "SELECT suggestion, EXISTS (
    SELECT 1 FROM chat_entries WHERE chat = ?1 AND number = suggestion ->> '$.reply.number'
  ) FROM chat_suggestions WHERE chat = ?1";
  let found = look.query_row(find, [sql(chat)], |row| {
    let kept = serde_json::from_str::<Kept>(row.get_ref(0)?.as_str()?);
    Ok((kept, row.get::<_, bool>(1)?))
  });
  Ok(match found.optional()? {
    Some((Ok(kept), true)) => Some(kept),
    Some((Ok(kept), false)) => Some(Kept { reply: None, ..kept }),
    Some((Err(error), _)) => {
      tracing::error!(%error, chat, "what was suggested in a chat cannot be read");
      None
    }
    None => None,
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn suggestion_is_read_from_before_it_knew_what_was_offered() {
    let by = r#"{"agent":"Codex","account":"main","model":null,"effort":null}"#;
    for begun in ["", r#""begun":6,"#] {
      let reply =
        format!(r#"{{"number":9,{begun}"at":1,"by":{by},"from_cache":true,"is_asked":true,"words":"Commit this"}}"#);
      let spent = r#"{"requests":2,"input":1000,"cached_input":900,"output":10}"#;
      let kept: Kept =
        serde_json::from_str(&format!(r#"{{"reply":{reply},"asks_no_more":false,"spent":{spent}}}"#)).unwrap();
      let reply = kept.reply.unwrap();
      assert_eq!(
        (reply.words.as_deref(), reply.offered_history),
        (Some("Commit this"), false)
      );
      assert_eq!((kept.spent.requests, kept.spent.input), (2, 1000));
    }
  }
}
