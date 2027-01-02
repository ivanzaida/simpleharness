use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref};
use lurq::node::Element;
use lurq::node::padding::Padding;
use simpleharness_link::chat::Now;
use simpleharness_link::goal::Goal;
use simpleharness_ui::motion::Appears;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::to_the_end;

use super::TranscriptProps;
use super::reading::Reading;
use crate::desk::Desk;
use crate::known::Known;
use crate::story::{Compacts, Helper, HelperIsAt, Key, Line, Says, last_turn_is_over};

#[derive(Clone)]
pub struct ToTheEndProps {
  pub id: Arc<str>,
  pub of: TranscriptProps,
  pub reading: Reading,
  pub on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for ToTheEndProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.of, &self.reading) == (&other.id, &other.of, &other.reading)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

pub struct ToTheEnd {
  works: Memo<Option<Arc<str>>>,
  has_new_answer: Memo<bool>,
  appears: Appears,
  /// At the end all is seen, and the mark would be gone before the button is.
  shown_last: Ref<(Option<Arc<str>>, bool)>,
}

impl Component for ToTheEnd {
  type Props = ToTheEndProps;

  fn create(ctx: &mut Ctx) -> Self {
    let ToTheEndProps { of, reading, .. } = ctx.props::<ToTheEndProps>().clone();
    let works = {
      let (known, of) = (Desk::of(ctx).known.clone(), of.clone());
      ctx.memo(move || who_works(&known, &of))
    };
    let answered = ctx.memo(move || last_answered_turn(&of.lines()));
    let appears = Appears::of(ctx, reading.is_away().get_untracked());
    ctx.on_effect({
      let (answered, reading) = (answered.clone(), reading.clone());
      move || {
        let (answered, is_away) = (answered.get(), reading.is_away().get());
        if !is_away {
          set(reading.last_seen_answer(), answered);
        }
      }
    });
    Self {
      appears,
      shown_last: Ref::new((None, false)),
      works,
      has_new_answer: ctx.memo(move || {
        let (answered, seen) = (answered.get(), reading.last_seen_answer().get());
        answered > seen
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ToTheEndProps {
      id, reading, on_press, ..
    } = ctx.props::<ToTheEndProps>().clone();
    let is_away = reading.is_away().get();
    let Some(seen) = self.appears.seen(ctx, is_away) else {
      return Column::new();
    };
    if is_away {
      self.shown_last.set((self.works.get(), self.has_new_answer.get()));
    }
    let (works, has_new_answer) = self.shown_last.get();
    // Its shadow reaches further than it does.
    Column::new()
      .overflow_visible()
      .opacity(seen)
      .inert(!is_away)
      .on_wheel(reading.hears_wheel())
      .padding(Padding::new().bottom(Space::Md.px() + reading.covered_below().get()))
      .child(to_the_end::ToTheEnd {
        id,
        works,
        has_new_answer,
        on_press,
      })
  }
}

/// Whoever waits for the person does not work.
fn who_works(known: &Known, of: &TranscriptProps) -> Option<Arc<str>> {
  let (chat, is_away) = (&of.chat, known.is_away());
  let (asked, last) = (chat.asked.get(), chat.answers.get());
  let last = last.map(|by| Arc::from(&*by.agent));
  let helper_waits = |helper: u32| asked.iter().any(|asked| asked.who.helper == Some(helper));
  let own_agent_waits = asked
    .iter()
    .any(|asked| asked.who.helper.is_none() && asked.who.script.is_none());
  let works = |helper: &Helper| helper.works() && helper.is_at != HelperIsAt::Place && !helper_waits(helper.number);
  let (own, any) = chat.helpers.with(|helpers| {
    let name = |helper: &Helper| Arc::from(&*helper.by.agent);
    let own = of.helper(helpers).filter(|helper| works(helper)).map(name);
    let any = helpers.iter().rev().find(|helper| works(helper));
    (own, any.map(|helper| name(helper)))
  });
  let has_goal = chat.goal.with(|goal| {
    let is_at_work = |goal: &Arc<Goal>| goal.state.is_at_work();
    goal.as_ref().is_some_and(is_at_work)
  });
  // A question of a helper has the whole chat wait, while its own agent works on.
  let is_idle = chat
    .listed
    .with(|listed| listed.as_ref().is_none_or(|listed| listed.chat.now == Now::Idle));
  let own_agent_can_work = !is_idle && !own_agent_waits;
  let (is_turn_open, sums_up) = chat.lines.with(|lines| (!last_turn_is_over(lines), who_sums_up(lines)));
  if is_away {
    None
  } else if of.helper.is_some() {
    own
  } else if is_turn_open && own_agent_can_work {
    last
  } else {
    let sums_up = sums_up.filter(|_| own_agent_can_work);
    let of_goal = last.filter(|_| has_goal && !own_agent_waits);
    sums_up.or(any).or(of_goal)
  }
}

fn who_sums_up(lines: &[Arc<Line>]) -> Option<Arc<str>> {
  let says = lines.iter().rev().find_map(|line| match &line.says {
    Says::Compacts(compacts) => Some(Some(compacts)),
    Says::Agent { .. } => Some(None),
    _ => None,
  });
  match says.flatten()? {
    Compacts { by, end: None, .. } => Some(Arc::from(&*by.agent)),
    _ => None,
  }
}

/// A message parts a turn, and only the last part has its end. What was said before that is of the same answer.
fn last_answered_turn(lines: &[Arc<Line>]) -> Option<u64> {
  let (mut has_words, mut answered) = (false, None);
  for line in lines.iter().rev() {
    match (&line.says, line.key) {
      (Says::Text(_), _) => has_words = true,
      (Says::Agent { ended, .. }, Key::Entry(number) | Key::GoesOnAfter(number) | Key::Several(number)) => {
        answered = ended.map(|_| number).or(answered);
        if has_words && answered.is_some() {
          return answered;
        }
        has_words = false;
      }
      _ => {}
    }
  }
  None
}
