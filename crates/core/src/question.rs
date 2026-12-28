pub use simpleharness_link::question::{AskedInPage, Choice, ChoiceOption, Picked, PlanReply, ProposedPlan, Who};
use simpleharness_link::chat::ChatId;
use simpleharness_link::mail::{AskedToGoOn, SuggestedChat};
use simpleharness_link::scripts::{Allows, ScriptAnswer, ScriptAsks, ToRun};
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
  InPage(Asked<AskedInPage, bool>),
  ToRun(Asked<ToRun, Allows>),
  OfScript(Asked<ScriptAsks, ScriptAnswer>),
  GoesOn(Asked<AskedToGoOn, bool>),
  /// The answer is the chat that was begun for it.
  NewChat(Asked<SuggestedChat, ChatId>),
}

impl Question {
  pub fn who(&self) -> &Who {
    match self {
      Self::Approval(asked) => &asked.who,
      Self::Choices(asked) => &asked.who,
      Self::Plan(asked) => &asked.who,
      Self::InPage(asked) => &asked.who,
      Self::ToRun(asked) => &asked.who,
      Self::OfScript(asked) => &asked.who,
      Self::GoesOn(asked) => &asked.who,
      Self::NewChat(asked) => &asked.who,
    }
  }
}

pub(crate) fn answers(asks: &ScriptAsks, answer: &ScriptAnswer) -> bool {
  match (asks, answer) {
    (ScriptAsks::Words { .. }, ScriptAnswer::Words(_)) | (ScriptAsks::Confirm { .. }, ScriptAnswer::Confirmed(_)) => {
      true
    }
    (ScriptAsks::Choice { options, .. }, ScriptAnswer::Chosen(chosen)) => *chosen < options.len(),
    _ => false,
  }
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

  pub async fn may_run(&self, who: &Who, to_run: ToRun) -> Option<Allows> {
    self.ask(who, to_run, Question::ToRun).await
  }

  pub async fn ask_for_script(&self, who: &Who, asks: ScriptAsks) -> Option<ScriptAnswer> {
    self.ask(who, asks, Question::OfScript).await
  }

  pub async fn may_go_on(&self, who: &Who, asks: AskedToGoOn) -> Option<bool> {
    self.ask(who, asks, Question::GoesOn).await
  }

  pub async fn suggest(&self, who: &Who, chat: SuggestedChat) -> Option<ChatId> {
    self.ask(who, chat, Question::NewChat).await
  }

  async fn ask<Q, A>(&self, who: &Who, what: Q, wrap: fn(Asked<Q, A>) -> Question) -> Option<A> {
    let (answer, answered) = oneshot::channel();
    let who = who.clone();
    self.0.send(wrap(Asked { who, what, answer })).await.ok()?;
    answered.await.ok()
  }
}
