use std::sync::Arc;

use simpleharness_link::approval::Decision;
use simpleharness_link::chat::{Question, Reply};
use simpleharness_link::question::Who;
use simpleharness_link::scripts::ScriptNews;
use simpleharness_link::turn::Step;

use crate::story::lines::event::{Event, News};
use crate::story::{Asked, Decided, Edit};

pub struct Deciding {
  pub decided: Decided,
  is_settled: bool,
  has_ended: bool,
}

impl Deciding {
  pub fn new(asked: Arc<Asked>, reply: Option<&Reply>) -> Self {
    let is_allowed = matches!(reply, Some(Reply::Decision(Decision::Allow { .. })));
    let edit = match is_allowed {
      true => Edit::Allowed,
      false => Edit::NotApplied,
    };
    Self {
      decided: Decided { asked, edit },
      is_settled: !is_allowed,
      has_ended: false,
    }
  }

  pub fn hears(&mut self, event: &Event) {
    let asked = self.decided.asked.clone();
    let Question::Approval(approval) = &asked.question else {
      return;
    };
    if self.is_settled {
      return;
    }
    let (own, script) = (&approval.call.id, run_of(&asked.who));
    let is_its_agent = script.is_none() && event.helper == asked.who.helper;
    match &event.news {
      // It can come after the end of a turn that was stopped.
      News::Changed { call, files } if call == own => {
        let is_from = |who: &Who| who.helper == asked.who.helper && run_of(who) == script;
        if files.first().is_some_and(|file| is_from(&file.who)) {
          self.is_applied();
        }
      }
      News::CameBack { id, back } if is_its_agent && id == own => self.came_back(back.answer.failed),
      News::OfScript { run, what, .. } if script == Some(*run) => match &**what {
        ScriptNews::Step(Step::ToolResult { id, answer }) if id == own => self.came_back(answer.failed),
        ScriptNews::Ended(_) => self.ends(),
        _ => {}
      },
      // A later turn can use the same id for another call.
      News::Called(called) if is_its_agent && called.id == *own => self.is_settled = self.has_ended,
      News::Ended(_) | News::Begun(..) | News::Handed { .. } if is_its_agent => self.ends(),
      _ => {}
    }
  }

  fn came_back(&mut self, has_failed: bool) {
    match has_failed {
      true => self.decided.edit = Edit::NotApplied,
      false => self.is_applied(),
    }
  }

  fn is_applied(&mut self) {
    self.decided.edit = Edit::Applied;
    self.is_settled = true;
  }

  fn ends(&mut self) {
    self.decided.edit = Edit::NotApplied;
    self.has_ended = true;
  }
}

fn run_of(who: &Who) -> Option<u64> {
  who.script.as_ref().map(|script| script.run)
}
