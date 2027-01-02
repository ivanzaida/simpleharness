use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::told::Told;
use simpleharness_ui::kept::Kept;
use simpleharness_ui::signals::set;
use simpleharness_ui::step::State;
use tokio::sync::Notify;
use tokio_util::task::AbortOnDropHandle;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::Pane;
use crate::story::{AtWork, Line, Opens, Says};

#[derive(Clone, Debug, PartialEq)]
pub enum Got<T> {
  NotYet,
  Is(T),
  No(Told),
}

pub struct Following<T: Send + Sync + 'static> {
  pub got: Signal<Got<T>>,
  again: Arc<Notify>,
  _asking: AbortOnDropHandle<()>,
}

impl<T: PartialEq + Send + Sync + 'static> Following<T> {
  pub fn begin(
    ctx: &mut Ctx,
    desk: &Desk,
    kept: &Kept,
    chat: &OpenChat,
    pane: Option<Pane>,
    ask: impl Fn() -> Option<Ask> + Send + Sync + 'static,
    read: fn(Reply) -> Option<T>,
  ) -> Self {
    let got = kept.get("got", || Signal::new(Got::NotYet));
    let again = Arc::new(Notify::new());
    let steps = {
      let chat = chat.clone();
      ctx.memo(move || {
        let (lines, helpers) = (chat.lines.get(), chat.helpers.get());
        let own = over(&lines, chat.work.get().as_deref());
        let of_helpers = helpers.iter().map(|helper| over(&helper.lines, helper.work.as_deref()));
        own + of_helpers.sum::<usize>()
      })
    };
    let is_in_front = {
      let side = desk.side.clone();
      move || pane.as_ref().is_none_or(|pane| side.is_open(pane))
    };
    let comes_to_the_front = ctx.memo(is_in_front.clone());
    ctx.on_effect({
      let (files, connection) = (chat.files.clone(), desk.known.connection().clone());
      let again = again.clone();
      move || {
        steps.get();
        files.with(|_| ());
        connection.with(|_| ());
        if comes_to_the_front.get() {
          again.notify_one();
        }
      }
    });
    let asking = {
      let (desk, again, got) = (desk.clone(), again.clone(), got.clone());
      async move {
        loop {
          // Never before the last answer is there: steps that end one soon after the other would put it off for ever.
          again.notified().await;
          // What nobody sees is read as it comes to the front again.
          if is_in_front()
            && let Some(ask) = ask()
          {
            let answer = desk.known.ask(ask).await;
            hear(&desk, answer, read, &got).await;
          }
        }
      }
    };
    Self {
      got,
      again,
      _asking: AbortOnDropHandle::new(desk.runtime().spawn(asking)),
    }
  }

  pub fn again(&self) -> impl Fn() + Send + Sync + use<T> {
    let again = self.again.clone();
    move || again.notify_one()
  }
}

async fn hear<T: PartialEq + Send + Sync + 'static>(
  desk: &Desk,
  answer: Result<Reply, Refusal>,
  read: fn(Reply) -> Option<T>,
  to: &Signal<Got<T>>,
) {
  let now = match answer {
    Ok(reply) => read(reply).map(Got::Is),
    Err(refusal) => {
      // The window learns that a runner has gone only a moment after it has left an answer out.
      desk.clock.gather().await;
      let has_nothing = to.with_untracked(|got| matches!(got, Got::NotYet));
      let is_meant = desk.known.is_there() || (has_nothing && desk.known.is_away());
      is_meant.then_some(Got::No(refusal.told))
    }
  };
  if let Some(now) = now {
    set(to, now);
  }
}

fn over(lines: &[Arc<Line>], work: Option<&AtWork>) -> usize {
  let is_over = |line: &Arc<Line>| match &line.says {
    Says::Step(step) => match &step.opens {
      Opens::Steps(steps) => over(steps, None),
      _ => usize::from(!matches!(step.state, State::Running { .. } | State::LastSeen { .. })),
    },
    _ => 0,
  };
  let at_work = work.map_or(&[][..], |work| &work.made.lines);
  lines.iter().chain(at_work).map(is_over).sum()
}
