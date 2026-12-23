//! What the core asks the person, and how the answer comes back.

pub use simpleharness_link::question::{Choice, ChoiceOption, Picked, Who};
use tokio::sync::{mpsc, oneshot};

use crate::tools::approval::{Decision, Request};

/// One question that waits for its answer. To drop it is an answer too, and means no. So the chat keeps it while no window
/// is there: the next one shows it again.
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

/// Whether this answers these questions: one answer for each, with labels that were offered. A question can be left out.
pub(crate) fn fits(picked: &[Picked], choices: &[Choice]) -> bool {
  let fits = |(picked, choice): (&Picked, &Choice)| {
    let labels = &picked.labels;
    let is_offered = |label: &String| choice.options.iter().any(|option| option.label == *label);
    let is_there_once = |label: &String| labels.iter().filter(|other| *other == label).count() == 1;
    (choice.several || labels.len() <= 1) && labels.iter().all(|label| is_offered(label) && is_there_once(label))
  };
  picked.len() == choices.len() && picked.iter().zip(choices).all(fits)
}

/// Where questions are asked. All parts of a chat have the same one.
#[derive(Clone, Debug)]
pub struct Questions(mpsc::Sender<Question>);

impl Questions {
  /// The receiver belongs to the chat. They come one after the other, and several can be open.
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
