//! What the core asks the person, and how the answer comes back.

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::tools::approval::{Decision, Request};

/// Who is asking, or calling a tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Who {
  /// As the person knows it: `DeepSeek`.
  pub agent: String,
  /// The agent that handed it the work, if it is a helper.
  pub helper_of: Option<String>,
}

/// One question that waits for its answer. Whoever shows it can drop it: that is an answer too, and means no.
#[derive(Debug)]
pub struct Asked<Q, A> {
  pub who: Who,
  pub what: Q,
  answer: oneshot::Sender<A>,
}

impl<Q, A> Asked<Q, A> {
  pub fn answer(self, answer: A) {
    // Without a receiver the turn was stopped in the meantime.
    let _ = self.answer.send(answer);
  }

  /// Comes back once nobody waits for the answer any more, because the turn was stopped. The question can then go.
  pub async fn withdrawn(&mut self) {
    self.answer.closed().await;
  }
}

#[derive(Debug)]
pub enum Question {
  /// May this call run?
  Approval(Asked<Request, Decision>),
  /// What `ask_user` asks. One answer for each of them, in their order.
  Choices(Asked<Vec<Choice>, Vec<Picked>>),
}

/// A question of an agent with answers to choose from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
  pub question: String,
  pub options: Vec<ChoiceOption>,
  /// More than one of them can be taken.
  #[serde(default)]
  pub several: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceOption {
  pub label: String,
  /// What it means to take this one.
  #[serde(default)]
  pub description: String,
}

/// What the person answered to one [`Choice`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
  /// The labels of the options taken.
  pub labels: Vec<String>,
  /// What they wrote themselves, in place of the options or beside them.
  pub words: Option<String>,
}

/// Where questions are asked. All parts of a chat have the same one.
#[derive(Clone, Debug)]
pub struct Questions(mpsc::Sender<Question>);

impl Questions {
  /// The receiver belongs to whoever shows the questions. They come one after the other, and several can be open.
  pub fn new() -> (Self, mpsc::Receiver<Question>) {
    let (sender, receiver) = mpsc::channel(16);
    (Self(sender), receiver)
  }

  /// Waits for as long as the person takes. `None` means that they dropped the question, or that nobody is there.
  pub async fn approve(&self, who: &Who, request: Request) -> Option<Decision> {
    self.ask(who, request, Question::Approval).await
  }

  /// The same for the questions of `ask_user`.
  pub async fn choose(&self, who: &Who, choices: Vec<Choice>) -> Option<Vec<Picked>> {
    self.ask(who, choices, Question::Choices).await
  }

  async fn ask<Q, A>(&self, who: &Who, what: Q, wrap: fn(Asked<Q, A>) -> Question) -> Option<A> {
    let (answer, answered) = oneshot::channel();
    let who = who.clone();
    self.0.send(wrap(Asked { who, what, answer })).await.ok()?;
    answered.await.ok()
  }
}
