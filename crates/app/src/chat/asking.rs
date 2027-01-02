use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::Question;
use simpleharness_link::question::Who;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::words::in_one_line;

use crate::chat::approval::{ApprovalRow, ApprovalRowProps, can_be_compared};
use crate::chat::comes::{WasOpen, comes};
use crate::chat::proposed_plan::{PlanCard, PlanCardProps};
use crate::chat::question::{QuestionCard, QuestionCardProps};
use crate::desk::Desk;
use crate::known::{Known, OpenChat, Opening};
use crate::place::{Places, Proposes, Side};
use crate::story::{Asked, Helper, Key, Line, Run, Says};
use crate::web::pages::Pages;

const STAYS: Duration = Duration::from_millis(400);

#[derive(Clone, PartialEq)]
pub struct AskingProps {
  pub chat: OpenChat,
}

pub struct Asking {
  places: Places,
  was_open: WasOpen,
  has_focus: Arc<AtomicBool>,
}

impl Component for Asking {
  type Props = AskingProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (places, chat) = (Desk::of(ctx).places.clone(), ctx.props::<AskingProps>().chat.clone());
    let has_focus = Arc::new(AtomicBool::new(false));
    ctx.on_effect({
      let (places, has_focus) = (places.clone(), has_focus.clone());
      move || {
        // At the press: what one types goes on in the box, however late the runner tells that it has the answer.
        if is_answered_as_the_last(&chat) && has_focus.swap(false, Ordering::Relaxed) {
          places.to_message_box();
        }
      }
    });
    Self {
      places,
      was_open: WasOpen::default(),
      has_focus,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<AskingProps>().chat.clone();
    let waiting_behind = chat.asked.with(|asked| shown(asked).count().saturating_sub(1));
    let moves = self.was_open.moves(&chat);
    let [comes_in, goes_out] = [(); 2].map(|()| self.has_focus.clone());
    let leads_on = {
      let (chat, places) = (chat.clone(), self.places.clone());
      move || {
        let leads_on = is_answered_as_the_last(&chat);
        comes_in.store(!leads_on, Ordering::Relaxed);
        if leads_on {
          places.to_message_box();
        }
      }
    };
    let (oldest, answered) = (oldest(&chat), answered(&chat).get());
    let only_stays = oldest.is_none();
    let shown = oldest.or_else(|| answered.map(|answered| answered.asked.clone()));
    let asks = shown.and_then(|asked| match asked.question {
      // The next one takes the place of this one, so the focus stays where it is.
      Question::Approval(_) | Question::ToRun(_) => Some(ctx.mount_keyed::<ApprovalRow>(
        "approval",
        ApprovalRowProps {
          chat,
          asked,
          waiting_behind,
        },
      )),
      Question::Choices(_) | Question::OfScript(_) => {
        let key = format!("question-{}", asked.number);
        Some(ctx.mount_keyed::<QuestionCard>(
          &key,
          QuestionCardProps {
            chat,
            asked,
            waiting_behind,
          },
        ))
      }
      Question::Plan(_) => {
        // Questions of two chats can have the same number.
        let key = format!("plan-{}-{}", chat.identity, asked.number);
        Some(ctx.mount_keyed::<PlanCard>(
          &key,
          PlanCardProps {
            chat,
            asked,
            waiting_behind,
          },
        ))
      }
      Question::InPage(_) | Question::GoesOn(_) | Question::NewChat(_) => None,
    });
    let all = Column::new().width(Dimension::Pct(100.0));
    let all = match only_stays {
      true => all.pointer_events_none(),
      false => all,
    };
    all
      .on_focus(leads_on)
      .on_blur(move || goes_out.store(false, Ordering::Relaxed))
      .child(comes("card", asks, moves))
  }
}

struct Answered {
  asked: Arc<Asked>,
}

pub fn has_a_card(chat: &OpenChat) -> bool {
  oldest(chat).is_some() || answered(chat).get().is_some()
}

fn answered(chat: &OpenChat) -> Signal<Option<Arc<Answered>>> {
  chat.own(Key::Entry(0))
}

fn is_answered_as_the_last(chat: &OpenChat) -> bool {
  let answered = answered(chat).get();
  chat.asked.with(|asked| {
    let is_of_it = |answered: Arc<Answered>| shown(asked).all(|asked| asked.number == answered.asked.number);
    answered.is_some_and(is_of_it)
  })
}

pub fn is_asked(chat: &OpenChat, question: u64) -> bool {
  chat
    .asked
    .with_untracked(|asked| asked.iter().any(|asked| asked.number == question))
}

pub fn stays_for_the_next(desk: &Desk, chat: &OpenChat, question: u64) {
  let asked = chat.asked.with_untracked(|asked| {
    let own = shown(asked).find(|asked| asked.number == question)?;
    Some(own.clone())
  });
  let Some(asked) = asked else { return };
  let now = Arc::new(Answered { asked });
  answered(chat).set(Some(now.clone()));
  let (is_over, chat) = (desk.clock.after(STAYS), chat.clone());
  desk.runtime().spawn(async move {
    is_over.await;
    let is_it = |own: &Option<Arc<Answered>>| own.as_ref().is_some_and(|own| Arc::ptr_eq(own, &now));
    if answered(&chat).with_untracked(is_it) {
      stays_no_more(&chat);
    }
  });
}

pub fn stays_no_more(chat: &OpenChat) {
  answered(chat).set(None);
  chat.shows_what_waited();
}

/// Else the line at work would come back above the card, only to go again for the next question.
pub fn holds_the_lines(chat: &OpenChat, asked: &[Arc<Asked>]) -> bool {
  let stays = answered(chat);
  let Some(own) = stays.get_untracked() else {
    return false;
  };
  let next = first(asked);
  if next.as_ref().is_some_and(|next| next.number != own.asked.number) {
    stays.set(None);
  }
  next.is_none()
}

fn oldest(chat: &OpenChat) -> Option<Arc<Asked>> {
  chat.asked.with(|asked| first(asked))
}

/// One that nobody can answer here must not hold back those of the helpers behind it.
fn shown(asked: &[Arc<Asked>]) -> impl Iterator<Item = &Arc<Asked>> {
  asked.iter().filter(|asked| asked.is_above_the_box())
}

pub fn first(asked: &[Arc<Asked>]) -> Option<Arc<Asked>> {
  shown(asked).next().cloned()
}

pub fn first_in_a_page(asked: &[Arc<Asked>]) -> Option<Arc<Asked>> {
  let mut asked = asked.iter();
  asked
    .find(|asked| matches!(asked.question, Question::InPage(_)))
    .cloned()
}

/// Also before the window knows it.
pub fn may_have_to_decide(chat: &OpenChat) -> bool {
  let (opening, oldest) = (chat.opening.get(), oldest(chat));
  opening == Opening::Reading || oldest.is_some()
}

/// `None` for the agent of the chat itself.
pub fn name_of(chat: &OpenChat, who: &Who) -> Option<Arc<str>> {
  let number = who.helper?;
  chat.who_helps.with(|who| {
    let own = who.iter().find(|helper| helper.number == number)?;
    Some(own.name.clone())
  })
}

pub fn asked_by(words: &Words, chat: &OpenChat, who: &Who) -> Option<String> {
  if let Some(script) = &who.script {
    let name = script_name(words, chat, script);
    if who.agent.starts_with('/') {
      return Some(name.to_string());
    }
    let helper = helper_and_agent(words, chat, who);
    let agent = helper.as_deref().unwrap_or(&who.agent);
    return Some(
      words
        .t_args("scripts.called_by", [("command", &*name), ("agent", agent)])
        .to_string(),
    );
  }
  let asked_by = helper_and_agent(words, chat, who).or_else(|| words.asked_by(who))?;
  Some(asked_by.to_string())
}

fn helper_and_agent(words: &Words, chat: &OpenChat, who: &Who) -> Option<Arc<str>> {
  name_of(chat, who).map(|name| words.helper(&in_one_line(&name), &who.agent))
}

/// For the desk. As an effect of the row it would write while the page is built, and all around the row would be built twice.
#[must_use = "it holds only as long as this is kept"]
pub fn follows_what_is_proposed(known: Known, side: Side, pages: Pages) -> Effect {
  Effect::new(move || {
    let chat = known.shown().get();
    let (asked, decided) = (chat.asked.get(), chat.decided.get());
    let next = first(&asked).filter(|asked| can_be_compared(&asked.question));
    let proposes = Proposes {
      chat: chat.identity,
      is_read: chat.opening.get() == Opening::There,
      open: asked.iter().map(|asked| asked.number).collect(),
      next: next.map(|asked| asked.number),
      decided: decided.as_ref().map(|decided| decided.asked.number),
      turn: chat.turn.get(),
      outlives_turn: decided.is_some_and(|decided| outlives_the_turn(&chat, &decided.asked.who)),
      is_written_in: pages.is_somebody_writing_in(&chat) || side.is_written_in_terminal(),
    };
    pages.lose_the_keys_if_hidden(&chat, || side.follows(&proposes));
  })
}

fn outlives_the_turn(chat: &OpenChat, who: &Who) -> bool {
  if let Some(script) = &who.script {
    let is_its_run = |run: &Run| run.script.run == script.run && run.end.is_none();
    let runs = |line: &Arc<Line>| matches!(&line.says, Says::Script(run) if is_its_run(run));
    if chat.lines.with(|lines| lines.iter().rev().any(runs)) {
      return true;
    }
  }
  let Some(number) = who.helper else {
    return false;
  };
  let is_at_work = |helper: &Arc<Helper>| helper.number == number && !helper.is_over();
  chat.helpers.with(|helpers| helpers.iter().any(is_at_work))
}

pub fn script_name(words: &Words, chat: &OpenChat, script: &simpleharness_link::scripts::Script) -> Arc<str> {
  match script.whose {
    simpleharness_link::commands::Whose::Person => words.t_args("scripts.yours", [("name", &script.name)]),
    _ => {
      let folder = chat.project.get().unwrap_or_default();
      let project = simpleharness_ui::words::split_path(&folder).0;
      words.t_args(
        "scripts.project",
        [("name", script.name.as_str()), ("project", &in_one_line(project))],
      )
    }
  }
}
