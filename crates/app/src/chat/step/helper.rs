use std::mem;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::visible::written_out;
use simpleharness_ui::step::{State, Word, step};
use simpleharness_ui::theme::Space;

use super::ALL;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::Pane;
use crate::story::{self, Helper, Says, Step};

#[derive(Clone, PartialEq)]
pub struct HelperIsAtProps {
  pub chat: OpenChat,
  pub helper: u32,
  pub id: Arc<str>,
}

pub struct HelperIsAt {
  says: Memo<Option<Vec<Word>>>,
}

impl Component for HelperIsAt {
  type Props = HelperIsAtProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let HelperIsAtProps { chat, helper, .. } = ctx.props::<HelperIsAtProps>().clone();
    let says = ctx.memo(move || {
      let is_shown = desk.side.is_open(&Pane::Helpers { helper: None });
      let helpers = chat.helpers.get();
      let own = helpers.iter().find(|own| own.number == helper)?;
      let at = last_running(own)?;
      (!is_shown).then(|| {
        sentence(
          &format!("{} is {}", written_out(&own.by.agent), at.did.to_lowercase()),
          at,
        )
      })
    });
    Self { says }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let id = ctx.props::<HelperIsAtProps>().id.clone();
    let Some(says) = self.says.get() else {
      return Column::new();
    };
    Column::new()
      .width(ALL)
      .padding_top(Space::Sm)
      .child(step(id, State::Done { after: None }, "").about(says))
  }
}

/// Between two words of a step is more room than between those of a sentence.
fn sentence(begins: &str, step: &Step) -> Vec<Word> {
  let mut says = vec![begins.to_owned()];
  let mut words = Vec::new();
  for word in &step.about {
    match word {
      story::Word::Plain(word) | story::Word::Link { name: word, .. } => says.push(word.clone()),
      story::Word::Code(code) => {
        words.extend(plain(&mut says));
        words.push(Word::Code(code.clone()));
      }
    }
  }
  words.extend(plain(&mut says));
  words
}

fn plain(says: &mut Vec<String>) -> Option<Word> {
  let words = mem::take(says);
  (!words.is_empty()).then(|| Word::Plain(words.join(" ")))
}

fn last_running(helper: &Helper) -> Option<&Step> {
  helper.lines.iter().rev().find_map(|line| match &line.says {
    Says::Step(step) if matches!(step.state, State::Running { .. }) => Some(step),
    _ => None,
  })
}
