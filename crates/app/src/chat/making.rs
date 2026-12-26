use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::step::{State, Word, step};
use simpleharness_ui::theme::Space;

use crate::chat::transcript::stands;
use crate::known::{OpenChat, makes_worktree};

#[derive(Clone, PartialEq)]
pub struct MakesWorktreeProps {
  pub chat: OpenChat,
}

pub struct MakesWorktree;

pub fn is_made_a_worktree(chat: &OpenChat) -> bool {
  chat
    .listed
    .with(|listed| listed.as_ref().is_some_and(|listed| makes_worktree(&listed.chat)))
}

impl Component for MakesWorktree {
  type Props = MakesWorktreeProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let since = ctx.props::<MakesWorktreeProps>().chat.worktree_is_made_since.get();
    let state = State::Running {
      since: since.unwrap_or_default(),
    };
    let line = step("makes-worktree", state, &words.t("worktrees.making.does"))
      .about([Word::Plain(words.t("worktrees.making.what").to_string())])
      .counts(since.is_some());
    Column::new()
      .width(Dimension::Pct(100.0))
      .describe("a11y_role", "status")
      .child(stands(None, Space::Xl.px(), line))
  }
}
