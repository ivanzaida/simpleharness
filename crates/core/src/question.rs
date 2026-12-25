pub use simpleharness_link::question::{AskedInPage, Choice, ChoiceOption, Picked, PlanReply, ProposedPlan, Who};
use tokio::sync::{mpsc, oneshot};

use crate::tools::approval::{Decision, Request};

/// To drop it is an answer too, and means no.
#[derive(Debug)]
pub struct Asked<Q, A> {
  pub who: Who,
  pub what: Q,
  answer: oneshot::Sender<A>,
}

impl<Q, A> Asked<Q, A> {
  pub fn answer(self, answer: A) {
    let _ = self.answer.send(answer);
  }

  pub async fn withdrawn(&mut self) {
    self.answer.closed().await;
  }
}

#[derive(Debug)]
pub enum Question {
  Approval(Asked<Request, Decision>),
  /// One answer for each of them, in their order.
  Choices(Asked<Vec<Choice>, Vec<Picked>>),
  Plan(Asked<ProposedPlan, PlanReply>),
  /// Whether they have done it.
  InPage(Asked<AskedInPage, bool>),
}

/// An answer without a label leaves its question out.
pub(crate) fn fits(picked: &[Picked], choices: &[Choice]) -> bool {
  let fits = |(picked, choice): (&Picked, &Choice)| {
    let labels = &picked.labels;
    let is_offered = |label: &String| choice.options.iter().any(|option| option.label == *label);
    let is_there_once = |label: &String| labels.iter().filter(|other| *other == label).count() == 1;
    (choice.several || labels.len() <= 1) && labels.iter().all(|label| is_offered(label) && is_there_once(label))
  };
  picked.len() == choices.len() && picked.iter().zip(choices).all(fits)
}

#[derive(Clone, Debug)]
pub struct Questions(mpsc::Sender<Question>);

impl Questions {
  pub fn new() -> (Self, mpsc::Receiver<Question>) {
    let (sender, receiver) = mpsc::channel(16);
    (Self(sender), receiver)
  }

  /// `None` means that they dropped the question, or that nobody is there.
  pub async fn approve(&self, who: &Who, request: Request) -> Option<Decision> {
    self.ask(who, request, Question::Approval).await
  }

  pub async fn choose(&self, who: &Who, choices: Vec<Choice>) -> Option<Vec<Picked>> {
    self.ask(who, choices, Question::Choices).await
  }

  pub async fn present(&self, who: &Who, plan: ProposedPlan) -> Option<PlanReply> {
    self.ask(who, plan, Question::Plan).await
  }

  pub async fn ask_in_page(&self, who: &Who, asked: AskedInPage) -> Option<bool> {
    self.ask(who, asked, Question::InPage).await
  }

  async fn ask<Q, A>(&self, who: &Who, what: Q, wrap: fn(Asked<Q, A>) -> Question) -> Option<A> {
    let (answer, answered) = oneshot::channel();
    let who = who.clone();
    self.0.send(wrap(Asked { who, what, answer })).await.ok()?;
    answered.await.ok()
  }
}
