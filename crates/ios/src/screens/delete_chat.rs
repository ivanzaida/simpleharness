use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, ScrollVertical, TextOverflow};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::chat::Opened;
use crate::look::{BUBBLE, MARGIN, PRESSED, Size, TOUCH, line, symbol, wrapped};
use crate::made_up::Worktree;
use crate::parts::ALL;
use crate::parts::buttons::{prominent, quiet};
use crate::parts::sheet::{Inside, most, sheet};
use crate::phone::Now;
use crate::stubs::Stub;

const AT_FIRST: usize = 3;
const BRANCH: f32 = 110.0;
/// Its middle scrolls: this much of the window stays for its head, its buttons and the screen above it.
const AROUND_THE_MIDDLE: f32 = 390.0;

pub struct DeleteSheet {
  shows_all: Signal<bool>,
}

impl Component for DeleteSheet {
  type Props = Opened;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      shows_all: Signal::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opened { shown, deletes, .. } = ctx.props::<Opened>().clone();
    let shows_all = self.shows_all.clone();
    let navigator = ctx.navigator();
    sheet(ctx, deletes.clone(), false, move |ctx| {
      let words = Words::of(ctx);
      let (_, chat) = shown.chat();
      let now = shown.phone.now(chat);
      let works = now == Now::AtWork || now.needs_the_person();
      let worktrees = &chat.worktrees;
      let mut parts: Vec<Element> = Vec::new();
      if worktrees.len() > 1 {
        let branches = worktrees.iter().map(|worktree| branch(&words, worktree, works));
        parts.push(rows(branches));
      }
      let goes = what_goes(&words, worktrees, works);
      parts.push(wrapped(&goes, Size::Subhead, Shade::Soft).width(ALL).into());
      parts.extend(lost(&words, worktrees, &shows_all));
      let most = most(ctx, AROUND_THE_MIDDLE);
      let middle = Column::new().width(ALL).spacing(12.0).with_children(parts);
      let middle = ScrollVertical::new(middle)
        .id("delete-middle")
        .width(ALL)
        .max_height(most);

      let keeps = deletes.clone();
      let cancel = prominent("keep-chat", &words.t("sheets.delete.cancel"), move || keeps.set(false));
      let (deletes, shown, navigator) = (deletes.clone(), shown.clone(), navigator.clone());
      let says = words.t("sheets.delete.delete");
      let delete = quiet("delete-chat", &says, Shade::Removed, move || {
        Stub::DeleteChat.stands_in();
        deletes.set(false);
        shown.phone.live(&shown.id).is_listed.set(false);
        if let Some(navigator) = &navigator {
          navigator.back();
        }
      });
      let both = Column::new().width(ALL).spacing(10.0).child(cancel).child(delete);
      Inside {
        title: words.t("sheets.delete.title"),
        back: None,
        parts: vec![middle.into()],
        last: both.into(),
      }
    })
  }
}

fn what_goes(words: &Words, worktrees: &[Worktree], works: bool) -> String {
  let mut says = Vec::new();
  match worktrees {
    [] if works => says.push(words.t("sheets.delete.agent_stops")),
    [] => says.push(words.t("sheets.delete.all_is_gone")),
    [own] => {
      if works {
        says.push(words.t("sheets.delete.only_the_agent_stops"));
      }
      says.push(words.t("sheets.delete.with_its_folder"));
      if own.commits > 0 && !own.is_merged {
        let branch = [("branch", &own.branch)];
        says.push(words.t_count_args("sheets.delete.commits_stay", own.commits, branch));
      }
    }
    [_, helpers @ ..] => {
      if works {
        says.push(words.t_count("sheets.delete.helpers_stop", helpers.len()));
      }
      says.push(words.t("sheets.delete.only_the_talk_is_gone"));
      says.push(words.t_count("sheets.delete.folders", worktrees.len()));
      if worktrees.iter().any(|worktree| !worktree.is_merged) {
        says.push(words.t("sheets.delete.unmerged_stay"));
      }
    }
  }
  says.join(" ")
}

fn lost(words: &Words, worktrees: &[Worktree], shows_all: &Signal<bool>) -> Vec<Element> {
  let names_the_branch = worktrees.len() > 1;
  let files = worktrees.iter().flat_map(|worktree| {
    let branch = names_the_branch.then_some(&*worktree.branch);
    worktree.lost.iter().map(move |file| (branch, &**file))
  });
  let files: Vec<_> = files.collect();
  if files.is_empty() {
    return Vec::new();
  }
  let hidden = match shows_all.get() {
    true => 0,
    false => files.len().saturating_sub(AT_FIRST),
  };
  let says = words.t_count("sheets.delete.lost", files.len());
  let seen = files[..files.len() - hidden].iter();
  let mut drawn: Vec<Element> = seen.map(|(branch, file)| lost_file(*branch, file)).collect();
  if hidden > 0 {
    let shows_all = shows_all.clone();
    let more = Button::empty()
      .id("show-more")
      .width(ALL)
      .height(TOUCH)
      .padding_horizontal(MARGIN)
      .spacing(12.0)
      .align_items(Alignment::Center)
      .active(|style| style.opacity(PRESSED))
      .child(symbol("chevron-down").size(20.0).color(Shade::Soft))
      .child(line(&words.t("sheets.delete.more"), Size::Subhead, Shade::Text))
      .child(Row::new().flex(1.0))
      .child(line(&hidden.to_string(), Size::Subhead, Shade::Soft))
      .on_click(move |_| shows_all.set(true));
    drawn.push(more.into());
  }
  vec![
    wrapped(&says, Size::Subhead, Shade::Attention).width(ALL).into(),
    rows(drawn),
  ]
}

fn rows(rows: impl IntoIterator<Item = Element>) -> Element {
  Column::new()
    .width(ALL)
    .rounded(BUBBLE)
    .background(Shade::Frame)
    .clip()
    .with_children(rows)
    .into()
}

fn begins(of: &'static str) -> Row {
  Row::new()
    .width(ALL)
    .height(TOUCH)
    .padding_horizontal(MARGIN)
    .spacing(12.0)
    .align_items(Alignment::Center)
    .child(symbol(of).size(20.0).color(Shade::Soft))
}

fn branch(words: &Words, worktree: &Worktree, works: bool) -> Element {
  let state = match worktree.commits {
    _ if worktree.is_merged => words.t("sheets.delete.merged"),
    commits if works => words.t_count("sheets.delete.works_with_commits", commits),
    commits => words.t_count("sheets.delete.commits", commits),
  };
  let name = line(&worktree.branch, Size::Subhead, Shade::Text)
    .text_overflow(TextOverflow::Elipsis)
    .flex(1.0)
    .min_width(0.0);
  begins("git-branch")
    .child(name)
    .child(line(&state, Size::Subhead, Shade::Soft))
    .into()
}

fn lost_file(branch: Option<&str>, file: &str) -> Element {
  let branch = branch.map(|branch| {
    Row::new()
      .child(
        line(branch, Size::Subhead, Shade::Text)
          .text_overflow(TextOverflow::Elipsis)
          .max_width(BRANCH),
      )
      .child(line(":", Size::Subhead, Shade::Text))
  });
  let file = line(file, Size::Subhead, Shade::Text)
    .text_overflow(TextOverflow::ElipsisStart)
    .flex(1.0)
    .min_width(0.0);
  let both = Row::new()
    .flex(1.0)
    .min_width(0.0)
    .spacing(4.0)
    .with_children(branch)
    .child(file);
  begins("file").child(both).into()
}
