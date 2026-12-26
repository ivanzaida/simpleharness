use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::Now;
use simpleharness_link::worktree::Stage;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{State, Word, step};
use simpleharness_ui::theme::Space;

use crate::chat::transcript::stands;
use crate::known::OpenChat;

#[derive(Clone, PartialEq)]
pub struct MakesWorktreeProps {
  pub chat: OpenChat,
}

/// The first message waits for it, and takes the place of this line.
pub struct MakesWorktree {
  is_made: Memo<bool>,
  clock: Clock,
  since: Ref<Option<u64>>,
}

pub fn is_made_a_worktree(chat: &OpenChat) -> bool {
  chat.listed.with(|listed| {
    let chat = listed.as_ref().map(|listed| &listed.chat);
    let stage = chat.and_then(|chat| Some(chat.worktree.as_ref()?.stage));
    match stage {
      Some(Stage::Making) => true,
      // It begins with that in a moment.
      Some(Stage::Wanted) => chat.is_some_and(|chat| chat.now != Now::Idle),
      Some(Stage::Made | Stage::Removed) | None => false,
    }
  })
}

impl Component for MakesWorktree {
  type Props = MakesWorktreeProps;

  fn create(ctx: &mut Ctx) -> Self {
    let chat = ctx.props::<MakesWorktreeProps>().chat.clone();
    Self {
      is_made: ctx.memo(move || is_made_a_worktree(&chat)),
      clock: Clock::of(ctx),
      since: ctx.create_ref(None),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    if !self.is_made.get() {
      self.since.set(None);
      return Column::new();
    }
    let since = self.since.get().unwrap_or_else(|| self.clock.now());
    self.since.set(Some(since));
    let words = Words::of(ctx);
    let line = step(
      "makes-worktree",
      State::Running { since },
      &words.t("worktrees.making.does"),
    )
    .about([Word::Plain(words.t("worktrees.making.what").to_string())]);
    Column::new()
      .width(Dimension::Pct(100.0))
      .describe("a11y_role", "status")
      .child(stands(None, Space::Xl.px(), line))
  }
}
