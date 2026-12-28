use std::time::Duration;
use std::{mem, slice};

use tokio::time::timeout;

use super::message::Message;
use super::session::Session;
use super::{Cause, ChatApi, Talk, add_up};
use crate::agent::{Agent, AgentError, Fullness};
use crate::event::{Step, SumsUp};
use crate::keys::unique;
pub use older::cut;
use older::{begin_of_newest, last_said, question, weight};
pub use room::Weight;
use room::{Room, TokensPerByte};

mod older;
mod room;

const PATIENCE: Duration = Duration::from_secs(5);
/// No model that can work with tools holds so little, so for less nobody has to ask how much it holds.
const ALWAYS_FITS: u64 = 3_000;

#[derive(Default)]
pub struct Context {
  pub window: Option<u64>,
  has_asked: bool,
  refused: Option<u64>,
  has_tried: bool,
  has_failed: bool,
  pub is_last_resort: bool,
}

impl Context {
  pub fn of(window: Option<u64>) -> Self {
    Self {
      window,
      ..Self::default()
    }
  }

  pub fn has_answered(&mut self) {
    self.has_tried = false;
  }

  fn most(&self) -> Option<u64> {
    self.window.into_iter().chain(self.refused).min()
  }
}

struct Holds {
  tokens: u64,
  is_counted: bool,
  instructions_and_tools: u64,
  scale: TokensPerByte,
}

impl Talk<'_> {
  pub fn fullness(&self) -> Fullness {
    let holds = Holds::of(self);
    Fullness {
      holds: holds.is_counted.then_some(holds.tokens),
      fits: self.context.most(),
    }
  }
}

impl Holds {
  fn of(talk: &Talk) -> Self {
    let messages = &talk.session.messages[..];
    let counted = messages
      .iter()
      .enumerate()
      .rev()
      .find_map(|(place, message)| match message {
        Message::Model {
          tokens_so_far: Some(tokens),
          ..
        } => Some((place + 1, *tokens)),
        _ => None,
      });
    let weight = |messages| weight(messages, talk.sees);
    let known = counted.and_then(|(until, tokens)| {
      let (counted, new) = messages.split_at(until);
      let scale = TokensPerByte::counted(tokens, talk.instructions_and_tools + weight(counted))?;
      Some((tokens.saturating_add(scale.tokens(weight(new))), scale))
    });
    let guess = || {
      (
        TokensPerByte::GUESS.tokens(talk.instructions_and_tools + weight(messages)),
        TokensPerByte::GUESS,
      )
    };
    let is_counted = known.is_some();
    let (tokens, scale) = known.unwrap_or_else(guess);
    Self {
      tokens,
      is_counted,
      instructions_and_tools: scale.tokens(talk.instructions_and_tools),
      scale,
    }
  }

  fn room(&self, window: u64) -> Room {
    Room {
      window,
      instructions_and_tools: self.instructions_and_tools,
    }
  }
}

impl ChatApi {
  pub(super) async fn keep_room(&self, talk: &mut Talk<'_>) -> Result<(), AgentError> {
    let holds = Holds::of(talk);
    if talk.context.window.is_none() && !talk.context.has_asked && holds.tokens > ALWAYS_FITS {
      talk.context.has_asked = true;
      talk.context.window = self.window_of(&talk.model).await;
    }
    let room = talk.context.most().map(|window| holds.room(window));
    let is_short = |room: &Room| match talk.context.is_last_resort {
      true => room.is_nearly_gone(holds.tokens),
      false => room.is_short(holds.tokens),
    };
    if let Some(room) = room.filter(is_short)
      && !talk.context.has_failed
    {
      self.sum_up(talk, room, &holds).await?;
    }
    Ok(())
  }

  /// `false` if the conversation is still as it was.
  pub(super) async fn make_room(&self, talk: &mut Talk<'_>, cause: Cause) -> Result<bool, AgentError> {
    let holds = Holds::of(talk);
    let refused = talk.context.most().map_or(holds.tokens, |most| most.min(holds.tokens));
    // A limit in bytes says nothing of the tokens.
    if cause == Cause::TooManyTokens {
      talk.context.refused = Some(refused);
    }
    self.sum_up(talk, holds.room(refused), &holds).await
  }

  pub(super) fn pictures_shown(talk: &Talk) -> u64 {
    weight(&talk.session.messages, talk.sees).pictures
  }

  pub(super) fn is_hardly_more_than_instructions_and_tools(talk: &Talk) -> bool {
    let holds = Holds::of(talk);
    holds.room(holds.tokens).is_taken()
  }

  async fn window_of(&self, model: &str) -> Option<u64> {
    let models = match timeout(PATIENCE, self.models()).await {
      Ok(Ok(models)) => models,
      Ok(Err(error)) => {
        tracing::info!(provider = self.name, %error, "nobody says how much the model holds");
        return None;
      }
      Err(_) => return None,
    };
    models.into_iter().find(|listed| listed.id == model)?.context_window
  }

  /// If it comes to nothing the turn goes on with what it has. `Err` is for what every other request would meet too.
  async fn sum_up(&self, talk: &mut Talk<'_>, room: Room, holds: &Holds) -> Result<bool, AgentError> {
    let begins = begin_of_newest(&talk.session.messages, talk.sees, holds.scale, room.stays());
    let older = &talk.session.messages[..begins];
    let is_summary = |message: &Message| matches!(message, Message::Summary { .. });
    let since = older.iter().rposition(is_summary).map_or(0, |place| place + 1);
    let is_worth_it = room.is_worth_it(holds.scale.tokens(weight(&older[since..], talk.sees)));
    if talk.context.has_tried || room.is_taken() || !is_worth_it {
      return Ok(false);
    }
    let taken = talk.session.taken().len();
    let new = holds.scale.tokens(weight(&talk.session.messages[taken..], talk.sees));
    // If only the new message is too much, the API can refuse it all the same, and that must not cost what was said before.
    let at_once = begins <= taken && room.is_short(holds.tokens.saturating_sub(new));
    talk.context.has_tried = true;
    talk.context.has_failed = true;
    tracing::info!(
      provider = self.name,
      tokens = holds.tokens,
      ?room,
      "the older part is summed up"
    );
    talk.steps.send(Step::SumsUp(SumsUp::Begun)).await;
    let Some(summary) = self.summary(talk, begins, room, holds.scale).await? else {
      talk.steps.send(Step::SumsUp(SumsUp::CameToNothing)).await;
      return Ok(false);
    };
    let saved = talk.session.shorten(begins, summary, at_once).await;
    saved.map_err(|error| self.not_saved(&error))?;
    talk.context.has_failed = false;
    talk.steps.send(Step::SumsUp(SumsUp::Done)).await;
    Ok(true)
  }

  async fn summary(
    &self,
    talk: &mut Talk<'_>,
    begins: usize,
    room: Room,
    scale: TokensPerByte,
  ) -> Result<Option<Message>, AgentError> {
    let (older, newest) = talk.session.messages.split_at(begins);
    let Ok(code) = unique() else {
      return Ok(None);
    };
    let mut most = scale.bytes(room.told_at_once());
    let answer = loop {
      let Some(question) = question(older, most, room, &code) else {
        return Ok(None);
      };
      let length = question.len();
      let request = talk.question(question);
      let mut aside = Session::aside();
      let answered = self.answer(&talk.client, &request, &mut aside, talk.steps).await;
      add_up(talk.used, aside.coming.usage.as_ref(), talk.context.window);
      match answered {
        Ok(()) => break mem::take(&mut aside.coming),
        Err(refusal) if refusal.cause.is_length() => most = most.min(length) / 2,
        Err(refusal) => {
          let AgentError::Failed(why) = refusal.error else {
            return Err(refusal.error);
          };
          tracing::info!(provider = self.name, %why, "the older part was not summed up");
          return Ok(None);
        }
      }
    };
    let is_whole = self.check_finish(&answer, talk.context.window).is_ok() && answer.calls.is_empty();
    let text = answer.text.trim();
    let summary = Message::Summary {
      text: text.into(),
      last_said: last_said(older, newest, scale.bytes(room.last_said())),
    };
    let tokens = |messages: &[Message]| scale.tokens(weight(messages, talk.sees));
    if !is_whole || text.is_empty() || tokens(slice::from_ref(&summary)) >= tokens(older) {
      tracing::info!(
        provider = self.name,
        is_whole,
        bytes = text.len(),
        "the summary is of no use"
      );
      return Ok(None);
    }
    Ok(Some(summary))
  }
}
