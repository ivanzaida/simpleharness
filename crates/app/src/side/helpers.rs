pub mod row;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::messages::Ask;
use simpleharness_link::worktree::WorktreeId;
use simpleharness_ui::helper_task;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{List, Picked, halves, nothing};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use self::row::{Row, rows};
use super::stops::{Rows, Work, asks, chosen};
use super::worktree::{BranchOfHelper, BranchOfHelperProps};
use crate::chat::transcript::{Transcript, TranscriptProps};
use crate::desk::Desk;
use crate::known::{OpenChat, Opening};
use crate::place::Pane;

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
pub struct HelpersProps {
  pub chat: OpenChat,
  pub helper: Option<u32>,
}

pub struct Helpers {
  desk: Desk,
  /// A helper changes with each word it writes, and hardly ever in what its row says.
  rows: Signal<Rows<Row>>,
  worktrees: Memo<Arc<[(u32, WorktreeId)]>>,
  first: Ref<Option<u32>>,
  on_press: Arc<dyn Fn(Picked<u32>) + Send + Sync>,
}

impl Component for Helpers {
  type Props = HelpersProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<HelpersProps>().chat.clone());
    let shown = ctx.signal(rows(&desk, &chat));
    ctx.on_effect({
      let (desk, chat, shown) = (desk.clone(), chat.clone(), shown.clone());
      move || set(&shown, rows(&desk, &chat))
    });
    let worktrees = {
      let helpers = chat.helpers.clone();
      ctx.memo(move || {
        helpers.with(|helpers| {
          let worktrees = helpers
            .iter()
            .filter_map(|helper| Some((helper.number, helper.worktree?)));
          worktrees.collect()
        })
      })
    };
    let on_press = {
      let (desk, rows) = (desk.clone(), shown.clone());
      move |picked| {
        let row = |number| rows.with_untracked(|rows| rows.shown.iter().find(|row| row.number == number).cloned());
        match picked {
          Picked::Chosen(helper) => desk.side.open(Pane::Helpers { helper: Some(helper) }),
          Picked::Stop(helper) => {
            let begun = row(helper).and_then(|row| row.works_since());
            let ask = |chat| Ask::StopHelper { chat, helper };
            asks(&desk, &chat, Work::StopHelper(helper), begun, ask);
          }
          Picked::GoOn(helper) => {
            let row = row(helper);
            let begun = row.as_ref().and_then(Row::over_since);
            let with = row.as_ref().and_then(Row::goes_on_with);
            let ask = |chat| Ask::GoOnHelper { chat, helper, with };
            asks(&desk, &chat, Work::LetHelperGoOn(helper), begun, ask);
          }
        }
      }
    };
    Self {
      desk,
      rows: shown,
      worktrees,
      first: ctx.create_ref(None),
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let HelpersProps { chat, helper } = ctx.props::<HelpersProps>().clone();
    let words = Words::of(ctx);
    let (rows, is_read) = (self.rows.get(), chat.opening.get() == Opening::There);
    let says = |text| match is_read {
      true => nothing(&words.t(text)),
      false => Column::new().into(),
    };
    let Some(number) = chosen(&self.first, helper, rows.shown.first().map(|row| row.number)) else {
      return says("helpers.no_helpers");
    };
    let below = match rows.shown.iter().find(|row| row.number == number) {
      Some(row) => self.chosen(ctx, chat, row),
      None => says("helpers.gone"),
    };
    if rows.shown.is_empty() {
      return below;
    }
    let why = rows.says_why(&words);
    let list = List {
      id: "pane-helper".into(),
      label: words.t("helpers.helpers"),
      items: rows
        .shown
        .iter()
        .map(|row| row.says(&words, &self.desk.clock))
        .collect(),
      chosen: Some(number),
      is_whole: false,
      on_press: self.on_press.clone(),
    };
    halves(list.stops(!self.desk.known.is_away(), why), Some(below))
  }
}

impl Helpers {
  fn chosen(&self, ctx: &mut Ctx, chat: OpenChat, row: &Row) -> Element {
    let number = row.number;
    let worktrees = self.worktrees.get();
    let worktree = worktrees.iter().find(|(helper, _)| *helper == number);
    let branch = worktree.map(|(helper, worktree)| {
      let props = BranchOfHelperProps {
        chat: chat.clone(),
        helper: *helper,
        worktree: *worktree,
      };
      let branch = ctx.mount_keyed::<BranchOfHelper>(&format!("branch-{helper}"), props);
      Column::new()
        .width(ALL)
        .flex_shrink(0.0)
        .padding_horizontal(Space::Md)
        .padding_top(Space::Md)
        .child(branch)
    });
    let helper = Some(number);
    let lines = ctx.mount_keyed::<Transcript>(&number.to_string(), TranscriptProps { chat, helper });
    Column::new()
      .size(ALL, ALL)
      .with_children(branch)
      .child(Column::new().width(ALL).flex(1.0).min_height(0.0).child(lines))
      .into()
  }
}

#[derive(Clone, PartialEq)]
pub struct HelperTaskProps {
  pub from: Arc<str>,
  pub text: Arc<str>,
}

pub struct HelperTask;

impl Component for HelperTask {
  type Props = HelperTaskProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let HelperTaskProps { from, text } = ctx.props::<HelperTaskProps>().clone();
    helper_task::HelperTask { from, text }
  }
}
