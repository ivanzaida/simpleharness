mod words;

use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use simpleharness_link::approval::{Approval, Decision, Need, Offer, Part};
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{ChatId, Question, Reply};
use simpleharness_link::commands::Whose;
use simpleharness_link::messages::Ask;
use simpleharness_link::question::Who;
use simpleharness_link::scripts::Allows;
use simpleharness_link::told::Told;
use simpleharness_ui::approval::Permissions;
use simpleharness_ui::approval::{self, OnPress, Press, When};
use simpleharness_ui::i18n::Words;

use crate::chat::asking::{asked_by, first, is_asked, stays_for_the_next, stays_no_more};
use crate::chat::title::{LeadsNow, TitleNow};
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::{Pane, Place};
use crate::story::{Asked, Key};

#[derive(Clone)]
pub struct ApprovalRowProps {
  pub chat: OpenChat,
  pub asked: Arc<Asked>,
  pub waiting_behind: usize,
}

impl PartialEq for ApprovalRowProps {
  fn eq(&self, other: &Self) -> bool {
    self.chat == other.chat && self.waiting_behind == other.waiting_behind && Arc::ptr_eq(&self.asked, &other.asked)
  }
}

#[derive(Clone, Default)]
struct Answer {
  /// It stays when the runner has taken it: the news that the question is gone can come later.
  press: Option<Press>,
  refused: Option<Told>,
}

fn answer(chat: &OpenChat, question: u64) -> Signal<Answer> {
  chat.own(Key::Entry(question))
}

pub fn is_answered(chat: &OpenChat, question: u64) -> bool {
  answer(chat, question).with_untracked(|answer| answer.press.is_some())
}

pub fn can_be_compared(question: &Question) -> bool {
  matches!(question, Question::Approval(approval) if words::can_be_compared(approval))
}

pub struct ApprovalRow {
  desk: Desk,
  on_press: OnPress,
  on_lost_focus: Arc<dyn Fn(u64) + Send + Sync>,
  of_task: Memo<Option<(Who, String)>>,
  last: Mutex<Option<approval::Approval>>,
  title: TitleNow,
  leads: LeadsNow,
}

impl Component for ApprovalRow {
  type Props = ApprovalRowProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<ApprovalRowProps>().chat.clone());
    let on_press = {
      let (desk, chat) = (desk.clone(), chat.clone());
      Arc::new(move |question, press, link: Option<&ElementRef>| pressed(&desk, &chat, question, press, link))
    };
    let of_task = {
      let chat = chat.clone();
      ctx.memo(move || {
        let (asked, tasks) = (chat.asked.get(), chat.tasks.get());
        match &first(&asked)?.question {
          Question::Approval(asks) => words::said_of_its_task(asks, &tasks),
          Question::Choices(_)
          | Question::Plan(_)
          | Question::InPage(_)
          | Question::ToRun(_)
          | Question::GoesOn(_)
          | Question::NewChat(_)
          | Question::OfScript(_) => None,
        }
      })
    };
    let on_lost_focus = {
      let places = desk.places.clone();
      Arc::new(move |question| {
        // Of a question that was withdrawn somebody may be about to press a button, and their Enter would send what is written.
        if is_answered(&chat, question) {
          places.to_message_box();
        }
      })
    };
    Self {
      desk,
      on_press,
      on_lost_focus,
      of_task,
      last: Mutex::default(),
      title: TitleNow::default(),
      leads: LeadsNow::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ApprovalRowProps {
      chat,
      asked,
      waiting_behind,
    } = ctx.props::<ApprovalRowProps>().clone();

    let Answer { press, refused } = answer(&chat, asked.number).get();
    let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
    // What is said of it has gone with the question, and the card stays as it was.
    let as_it_was = last.as_ref().filter(|last| last.number == asked.number);
    if let Some(last) = as_it_was.filter(|_| !is_asked(&chat, asked.number)) {
      return last.clone().into();
    }
    let has_pane = can_be_compared(&asked.question);
    let shown = has_pane.then(|| self.desk.side.shown().get()).flatten();
    let shown = shown.filter(|shown| shown.question == asked.number);
    let pane = Pane::Proposed { question: asked.number };
    let can_be_allowed = match &shown {
      Some(shown) if shown.cut => When::NotYet,
      Some(_) => When::Now,
      None if !has_pane => When::Now,
      None if self.desk.side.shows(&pane) => When::NotYet,
      None => When::OnceSeenAgain,
    };
    let words = Words::of(ctx);
    let (permissions, wants, mut offers) = match &asked.question {
      Question::ToRun(run) => {
        let own = asked.who.script.as_ref().is_some_and(|s| s.whose == Whose::Person);
        let label = words.t(if own { "scripts.more" } else { "scripts.changes" });
        let lines = run.since.as_ref().and_then(|_| {
          let source = asked.clone();
          let counted = ctx.future(asked.number, move |_| {
            let source = source.clone();
            async move {
              tokio::task::spawn_blocking(move || count_lines(&source))
                .await
                .map_err(|_| ())
            }
          });
          counted.state().with(|s| s.fulfilled_data().copied())
        });
        let permissions = Permissions {
          mode: chat.mode(),
          trusted_folders: run.trusted_folders,
          wants: run.wants.clone(),
          since: run.since.clone(),
          lines,
          code: if run.code.is_empty() {
            run.file.clone()
          } else {
            run.code.iter().map(|c| c.path.as_str()).collect::<Vec<_>>().join(", ")
          },
        };
        (
          Some(permissions),
          vec![],
          vec![approval::Offer {
            says: label.to_string(),
            detail: None,
            note: None,
          }],
        )
      }
      Question::Approval(asks) => {
        // The question can come before the command that it is about.
        let of_task = self.of_task.get();
        let known = &self.desk.known;
        let reader = written_to(asks).map(|to| words::Reader {
          title: self.title.get(known, to),
          leads: self.leads.get(known, to),
        });
        let said = words::Said::of(asks, &asked.who, of_task.as_ref());
        (
          None,
          words::wants(&words, asks, &said, shown.as_ref(), reader, &self.desk.clock),
          words::offers(&words, asks),
        )
      }
      _ => return Element::from(Column::new()),
    };
    let mut label = asked_by(&words, &chat, &asked.who);
    if let Some(number) = asked.who.helper
      && let Some(name) = &label
      && let Some(by) = chat
        .who_helps
        .with(|all| all.iter().find(|own| own.number == number).map(|own| own.by.clone()))
    {
      let known = &self.desk.known;
      let mut shown = name.clone();
      for part in [
        known.name_beside_others(&by.account),
        known.model_name(&by.account, by.model.as_deref()),
      ]
      .into_iter()
      .flatten()
      {
        shown = words
          .helper(&shown, &simpleharness_ui::words::in_one_line(&part))
          .to_string();
      }
      label = Some(shown);
    }
    let instead_of_once = allows_the_answer(&asked.question).then(|| offers.remove(0).says);
    let row = approval::Approval {
      id: "approval".into(),
      number: asked.number,
      agent: asked.who.agent.clone(),
      asked_by: label,
      waiting_behind,
      permissions,
      wants: wants.into(),
      instead_of_once,
      offers: offers.into(),
      can_be_allowed,
      can_be_answered: !self.desk.known.is_away(),
      answering: press,
      refused: refused.map(|told| words.told(&told).to_string()),
      on_press: self.on_press.clone(),
      on_lost_focus: self.on_lost_focus.clone(),
    };
    *last = Some(row.clone());
    row.into()
  }
}

fn allows_the_answer(question: &Question) -> bool {
  matches!(question, Question::Approval(asks) if asks.offers.first() == Some(&Offer::WithItsAnswer))
}

fn pressed(desk: &Desk, chat: &OpenChat, question: u64, press: Press, link: Option<&ElementRef>) {
  let allows_the_answer = chat.asked.with_untracked(|all| {
    let mut all = all.iter();
    all.any(|asked| asked.number == question && allows_the_answer(&asked.question))
  });
  let decision = match press {
    Press::Link { .. } if let Some(chat) = writes_to(chat, question) => {
      if desk.known.leads_to(chat) {
        desk.places.go(Place::Chat(chat));
      }
      return;
    }
    Press::Link { .. } => {
      let pane = Pane::Proposed { question };
      return match link {
        Some(link) => desk.side.lead_into(pane, link),
        None => desk.side.open(pane),
      };
    }
    Press::Allow => Decision::Allow {
      offer: allows_the_answer.then_some(0),
    },
    Press::Offer(at) => Decision::Allow {
      offer: Some(at + usize::from(allows_the_answer)),
    },
    Press::Deny => Decision::Deny { why: None },
  };
  let Some(number) = chat.number.get_untracked() else {
    return;
  };
  let answer = answer(chat, question);
  if answer.with_untracked(|answer| answer.press.is_some()) || !is_asked(chat, question) {
    return;
  }
  answer.set(Answer {
    press: Some(press),
    refused: None,
  });
  stays_for_the_next(desk, chat, question);
  let script = chat.asked.with_untracked(|all| {
    all
      .iter()
      .any(|a| a.number == question && matches!(a.question, Question::ToRun(_)))
  });
  let reply = if script {
    Reply::ToRun(match press {
      Press::Allow => Allows::Once,
      Press::Offer(_) => Allows::UntilItChanges,
      Press::Deny => Allows::No,
      Press::Link { .. } => unreachable!(),
    })
  } else {
    Reply::Decision(decision)
  };
  let ask = Ask::Answer {
    chat: number,
    question,
    reply,
  };
  let (known, chat) = (desk.known.clone(), chat.clone());
  desk.spawn(async move {
    if let Err(refusal) = known.ask(ask).await {
      stays_no_more(&chat);
      answer.set(Answer {
        press: None,
        refused: Some(refusal.told),
      });
    }
  });
}

fn writes_to(chat: &OpenChat, question: u64) -> Option<ChatId> {
  chat.asked.with_untracked(|asked| {
    let own = asked.iter().find(|asked| asked.number == question)?;
    let Question::Approval(approval) = &own.question else {
      return None;
    };
    written_to(approval)
  })
}

fn written_to(approval: &Approval) -> Option<ChatId> {
  approval.needs.iter().find_map(|need| match need {
    Need::Message { to, .. } => Some(*to),
    _ => None,
  })
}

fn count_lines(asked: &Asked) -> Lines {
  let mut total = Lines { added: 0, removed: 0 };
  if let Question::ToRun(run) = &asked.question {
    for file in &run.code {
      fn whole(part: &Option<Part<String>>) -> &str {
        match part {
          Some(Part::Whole(s)) => s,
          _ => "",
        }
      }
      let lines = simpleharness_link::diff::compare(whole(&file.before), whole(&file.after)).lines;
      total.added += lines.added;
      total.removed += lines.removed;
    }
  }
  total
}
