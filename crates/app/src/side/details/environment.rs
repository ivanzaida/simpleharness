use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::worktree::{Busy, Stage, Worktree, WorktreeId};
use simpleharness_ui::details::{Environment, OwnWorktree};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::{set, until};

use super::{CardProps, Kept, card_if_any};
use crate::computers::names;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::side::worktree::{BranchBeside, BranchBesideProps, Of, OfWorktree, beside, follows_all_of, of_chat};
use crate::way::Computer;

const BRANCH: &str = "branch";

pub struct EnvironmentOfChat {
  desk: Desk,
  stands: Memo<Stands>,
  of: OfWorktree,
  beside: Signal<Vec<WorktreeId>>,
  shows_all: Signal<bool>,
}

#[derive(Clone, PartialEq)]
struct Stands {
  worktree: Option<Worktree>,
  busy: Option<Busy>,
}

impl Component for EnvironmentOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<CardProps>().chat.clone());
    let stands = {
      let listed = chat.listed.clone();
      ctx.memo(move || {
        listed.with(|listed| Stands {
          worktree: listed
            .as_ref()
            .and_then(|listed| listed.chat.worktree.as_deref().cloned()),
          busy: listed
            .as_ref()
            .and_then(|listed| of_chat(listed.chat.now, listed.commands)),
        })
      })
    };
    let id = {
      let stands = stands.clone();
      move || {
        let worktree = stands.get().worktree?;
        (worktree.stage != Stage::Wanted).then_some(worktree.id)
      }
    };
    let says_more = {
      let (stands, lines) = (stands.clone(), chat.lines.clone());
      // A message can be refused since the folder has just gone, and then "Restore" has to be there.
      let refused = chat.refused.clone();
      move || (stands.get(), lines.with(|lines| lines.len()), refused.get())
    };
    follows_all_of(ctx, &desk, &chat);
    let made = ctx.signal(Vec::new());
    ctx.on_effect({
      let (desk, chat, made) = (desk.clone(), chat.clone(), made.clone());
      move || set(&made, beside(&desk, &chat))
    });
    Self {
      beside: made,
      shows_all: Kept::with(&chat).shows_all_worktrees,
      of: OfWorktree::new(ctx, &desk, &chat, id, says_more),
      desk,
      stands,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let CardProps { chat, on_press } = ctx.props::<CardProps>().clone();
    let around = chat.surroundings.get();
    let Some(folder) = chat.project.get() else {
      return card_if_any(None::<Element>);
    };
    let Stands { worktree, busy } = self.stands.get();
    let settings = self.desk.known.settings().get();
    let trusted = settings.project(&folder).map_or(0, |project| project.trusted.len());
    let mut menu = None;
    let worktree = worktree.map(|worktree| {
      let words = Words::of(ctx);
      let path = worktree.folder.as_str().into();
      let of = Of {
        id: BRANCH.into(),
        name: words.t("worktrees.new"),
        worktree: Some(worktree),
        helper: None,
        is_beside: false,
        is_over: false,
        busy,
      };
      let branch;
      (branch, menu) = self.of.drawn(&words, &of);
      OwnWorktree { path, branch }
    });
    let card = Environment {
      computer: (self.desk.computer != Computer::THIS).then(|| names::name(&Words::of(ctx), &self.desk)),
      trusted,
      folder: folder.into(),
      branch: around
        .as_ref()
        .and_then(|around| around.branch.as_deref().map(Arc::from)),
      worktree,
      instructions: around.map(|around| around.instructions.as_slice().into()),
      on_press,
    };
    let beside = self.beside.get().into_iter().map(|worktree| {
      let chat = chat.clone();
      Element::component_keyed::<BranchBeside>(format!("{worktree}"), BranchBesideProps { chat, worktree })
    });
    let card = Column::new()
      .width(Dimension::Pct(100.0))
      .child(card.with_worktrees(&self.shows_all, beside.collect()))
      .with_children(menu);
    card_if_any(Some(card))
  }
}

pub fn asks_for_instructions(desk: &Desk, chat: &OpenChat, request: Arc<str>) {
  desk.places.to_message_box();
  let text = chat.in_box_untracked().text;
  if text.with_untracked(|text| text.contains(&*request)) {
    return;
  }
  if !chat.sending.get_untracked() {
    write_behind(&text, &request);
    return;
  }
  // The box is emptied once the runner has what is in it now.
  let chat = chat.clone();
  desk.runtime().spawn(async move {
    until(&chat.sending, |is_sending| !is_sending).await;
    write_behind(&chat.in_box_untracked().text, &request);
  });
}

fn write_behind(text: &Signal<String>, request: &str) {
  text.update(|text| {
    // Two presses can wait for the same message, and then both come here at once.
    if text.contains(request) {
      return;
    }
    if text.trim().is_empty() {
      text.clear();
    }
    let gap = match &**text {
      "" => "",
      text if text.ends_with("\n\n") => "",
      text if text.ends_with('\n') => "\n",
      _ => "\n\n",
    };
    text.push_str(gap);
    text.push_str(request);
  });
}
