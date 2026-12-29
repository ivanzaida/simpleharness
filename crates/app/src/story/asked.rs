use std::sync::Arc;

use simpleharness_link::approval::{Approval, Decision, Need};
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::question::{Picked, PlanReply};
use simpleharness_link::visible::written_out;
use simpleharness_ui::question::Answer;

use crate::story::steps::words::text;
use crate::story::steps::{Call, is_a_change};
use crate::story::{Answers, Asked, Became, Outcome, ProposedPlan};

#[derive(Default)]
pub struct Permit {
  open: Vec<u64>,
  since: Option<u64>,
  pub was_asked: bool,
  is_for_a_change: bool,
  pub is_denied: bool,
  pub is_withdrawn: bool,
  pub server_tool: Option<(String, String)>,
  pub site: Option<String>,
}

impl Permit {
  pub fn asks(&mut self, question: u64, approval: &Approval) {
    self.open.push(question);
    self.was_asked = true;
    self.is_for_a_change = is_a_change(&approval.call.tool);
    self.is_withdrawn = false;
    self.server_tool = approval.needs.iter().find_map(|need| match need {
      Need::ServerTool { server, tool, .. } => Some((server.clone(), tool.clone())),
      _ => None,
    });
    let site = approval.needs.iter().find_map(|need| match need {
      Need::Open { url, .. } => Some(url.origin().ascii_serialization()),
      _ => None,
    });
    self.site = site.or(self.site.take());
  }

  pub fn open(&self) -> &[u64] {
    &self.open
  }

  pub fn asks_for_a_change(&self) -> bool {
    self.is_for_a_change && !self.open.is_empty()
  }

  pub fn answered(&mut self, question: u64, at: u64, reply: &Reply) {
    self.open.retain(|open| *open != question);
    match reply {
      Reply::Decision(Decision::Allow { .. }) => self.since = Some(at),
      _ => self.is_denied = true,
    }
  }

  pub fn withdrawn(&mut self, question: u64) {
    self.open.retain(|open| *open != question);
    self.is_withdrawn = true;
  }

  pub fn since(&self, called: u64) -> u64 {
    self.since.map_or(called, |allowed| allowed.max(called))
  }
}

pub struct Asking {
  pub asked: Arc<Asked>,
  pub reply: Option<Arc<Reply>>,
  pub is_withdrawn: bool,
}

impl Asking {
  pub fn new(asked: Arc<Asked>) -> Self {
    Self {
      asked,
      reply: None,
      is_withdrawn: false,
    }
  }

  pub fn is_open(&self) -> bool {
    self.reply.is_none() && !self.is_withdrawn
  }

  pub fn is_from(&self, call: &Call) -> bool {
    match &self.asked.question {
      Question::Choices(_) => call.is("ask_user"),
      Question::Plan(_) => call.is("present_plan"),
      Question::NewChat(_) => call.is("start_chat"),
      _ => false,
    }
  }

  pub fn has_the_plan_of(&self, call: &Call) -> bool {
    let Question::Plan(asked) = &self.asked.question else {
      return false;
    };
    // The runner writes out what is hidden in it, and takes the empty lines around it away.
    text(&call.arguments, "plan").is_some_and(|plan| written_out(plan).contains(&asked.plan))
  }

  pub fn many(&self) -> usize {
    match &self.asked.question {
      Question::Choices(choices) => choices.len(),
      _ => 0,
    }
  }

  pub fn answers(&self, works: bool) -> Option<Answers> {
    let (reply, Question::Choices(choices)) = (self.reply.as_deref()?, &self.asked.question) else {
      return None;
    };
    let picked: &[Picked] = match reply {
      Reply::Picked(picked) => picked,
      _ => &[],
    };
    let nothing = Picked::default();
    let answers = choices.iter().enumerate().map(|(at, choice)| {
      let picked = picked.get(at).unwrap_or(&nothing);
      Answer::for_card(&choice.question, picked)
    });
    Some(Answers {
      answers: answers.collect(),
      dropped: !matches!(reply, Reply::Picked(_)),
      works,
    })
  }

  pub fn proposed_plan(&self, works: bool, stopped: Option<Outcome>) -> Option<ProposedPlan> {
    let Question::Plan(plan) = &self.asked.question else {
      return None;
    };
    let became = match self.reply.as_deref() {
      Some(Reply::Plan(PlanReply::Start { .. })) => Became::Approved,
      Some(Reply::Plan(PlanReply::SendBack { different })) => Became::SentBack {
        different: different.clone(),
      },
      Some(_) => Became::Dropped,
      None => Became::Withdrawn(stopped?),
    };
    Some(ProposedPlan {
      title: plan.title.clone(),
      plan: plan.plan.as_str().into(),
      became,
      works,
    })
  }
}
