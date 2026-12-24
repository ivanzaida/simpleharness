use std::sync::Arc;

use simpleharness_link::approval::{Approval, Decision, Need};
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::question::Picked;
use simpleharness_ui::question::Answer;

use crate::story::{Answers, Asked};

#[derive(Default)]
pub struct Permit {
  open: Vec<u64>,
  since: Option<u64>,
  pub is_denied: bool,
  pub is_withdrawn: bool,
  pub server_tool: Option<(String, String)>,
  pub site: Option<String>,
}

impl Permit {
  pub fn asks(&mut self, question: u64, approval: &Approval) {
    self.open.push(question);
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

  pub fn many(&self) -> usize {
    match &self.asked.question {
      Question::Choices(choices) => choices.len(),
      Question::Approval(_) => 0,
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
      Answer::of(&choice.question, picked)
    });
    Some(Answers {
      answers: answers.collect(),
      dropped: !matches!(reply, Reply::Picked(_)),
      works,
    })
  }
}
