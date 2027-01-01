use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row, ScrollVertical, TextOverflow};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::router::Navigator;
use simpleharness_link::phone::{Ask, Reply, Worktree};
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use super::chat::Opened;
use super::step::loads;
use crate::live::works;
use crate::look::{BUBBLE, MARGIN, PRESSED, Size, TOUCH, line, symbol, wrapped};
use crate::parts::ALL;
use crate::parts::buttons::{prominent, quiet};
use crate::parts::card::Card;
use crate::parts::sheet::{Inside, most, sheet};

const AT_FIRST: usize = 3;
const BRANCH: f32 = 110.0;
/// Its middle scrolls: this much of the window stays for its head, its buttons and the screen above it.
const AROUND_THE_MIDDLE: f32 = 390.0;

pub struct DeleteSheet {
  shows_all: Signal<bool>,
  goes: Going,
}

#[derive(Clone)]
struct Going {
  opened: Opened,
  /// `None` until the computer has said what would be lost.
  worktrees: Signal<Option<Arc<Vec<Worktree>>>>,
  refused: Signal<Option<Told>>,
}

impl Going {
  fn asks(&self) {
    let here = &self.opened.here;
    let ask = Ask::Worktrees { chat: here.live.id };
    let own = self.clone();
    here.asks_then(ask, move |asked| match asked {
      Ok(Reply::Worktrees { all }) => own.worktrees.set(Some(Arc::new(all))),
      Ok(_) => own.worktrees.set(Some(Arc::default())),
      Err(why) => own.refused.set(Some(why)),
    });
  }

  fn deletes(&self, worktrees: &[Worktree], navigator: Option<Navigator>) {
    let here = &self.opened.here;
    let ask = Ask::Delete {
      chat: here.live.id,
      seen: worktrees.iter().map(|of| (of.id, of.seen.clone())).collect(),
    };
    set(&self.refused, None);
    let own = self.clone();
    here.asks_then(ask, move |asked| match asked {
      Ok(_) => {
        own.opened.deletes.set(false);
        if let Some(navigator) = navigator.filter(|_| own.opened.here.is_open()) {
          navigator.back();
        }
      }
      Err(why) => {
        own.refused.set(Some(why));
        // Something may have been added since.
        own.asks();
      }
    });
  }
}

impl Component for DeleteSheet {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let goes = Going {
      opened: ctx.props::<Opened>().clone(),
      worktrees: Signal::new(None),
      refused: Signal::new(None),
    };
    let shows_all = Signal::new(false);
    let (own, again) = (goes.clone(), shows_all.clone());
    ctx.on_effect(move || {
      if own.opened.deletes.get() {
        set(&again, false);
        set(&own.worktrees, None);
        set(&own.refused, None);
        own.asks();
      }
    });
    Self { shows_all, goes }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (goes, shows_all) = (self.goes.clone(), self.shows_all.clone());
    let deletes = goes.opened.deletes.clone();
    let navigator = ctx.navigator();
    sheet(ctx, deletes.clone(), false, move |ctx| {
      let words = Words::of(ctx);
      let here = &goes.opened.here;
      let commands = here
        .live
        .chat
        .with(|chat| chat.as_ref().map_or(0, |chat| chat.commands));
      let works = works(here.live.now()) || commands > 0;
      let (worktrees, refused) = (goes.worktrees.get(), goes.refused.get());
      let mut parts: Vec<Element> = Vec::new();
      match &worktrees {
        Some(worktrees) => parts.extend(what_is_lost(&words, worktrees, works, &shows_all)),
        None if refused.is_none() => parts.push(loads()),
        None => {}
      }
      if let Some(why) = refused {
        let card = Card {
          id: "delete-refused",
          says: &words.told(&why),
          shade: Shade::Attention,
          is_in_a_sheet: true,
        };
        parts.push(card.only_says());
      }
      let most = most(ctx, AROUND_THE_MIDDLE);
      let middle = Column::new().width(ALL).spacing(12.0).with_children(parts);
      let middle = ScrollVertical::new(middle)
        .id("delete-middle")
        .width(ALL)
        .max_height(most);

      let keeps = deletes.clone();
      let cancel = prominent("keep-chat", &words.t("sheets.delete.cancel"), move || keeps.set(false));
      let (goes, navigator) = (goes.clone(), navigator.clone());
      let says = words.t("sheets.delete.delete");
      let delete = worktrees.map(|worktrees| {
        quiet("delete-chat", &says, Shade::Removed, move || {
          goes.deletes(&worktrees, navigator.clone());
        })
      });
      let both = Column::new()
        .width(ALL)
        .spacing(10.0)
        .child(cancel)
        .with_children(delete);
      Inside {
        title: words.t("sheets.delete.title"),
        back: None,
        parts: vec![middle.into()],
        last: both.into(),
      }
    })
  }
}

fn what_is_lost(words: &Words, worktrees: &[Worktree], works: bool, shows_all: &Signal<bool>) -> Vec<Element> {
  let mut parts: Vec<Element> = Vec::new();
  if worktrees.len() > 1 {
    let branches = worktrees.iter().map(|worktree| branch(words, worktree, works));
    parts.push(rows(branches));
  }
  let goes = what_goes(words, worktrees, works);
  parts.push(wrapped(&goes, Size::Subhead, Shade::Soft).width(ALL).into());
  parts.extend(lost(words, worktrees, shows_all));
  parts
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
      if let Some(branch) = own.branch.as_deref().filter(|_| own.unmerged > 0) {
        let branch = [("branch", branch)];
        says.push(words.t_count_args("sheets.delete.commits_stay", whole(own.unmerged), branch));
      }
    }
    [_, helpers @ ..] => {
      if works {
        says.push(words.t_count("sheets.delete.helpers_stop", helpers.len()));
      }
      says.push(words.t("sheets.delete.only_the_talk_is_gone"));
      says.push(words.t_count("sheets.delete.folders", worktrees.len()));
      if worktrees.iter().any(|worktree| worktree.unmerged > 0) {
        says.push(words.t("sheets.delete.unmerged_stay"));
      }
    }
  }
  says.join(" ")
}

fn lost(words: &Words, worktrees: &[Worktree], shows_all: &Signal<bool>) -> Vec<Element> {
  let names_the_branch = worktrees.len() > 1;
  let files = worktrees.iter().flat_map(|worktree| {
    let branch = worktree.branch.as_deref().filter(|_| names_the_branch);
    worktree.lost.iter().map(move |file| (branch, &**file))
  });
  let files: Vec<_> = files.collect();
  if files.is_empty() {
    return Vec::new();
  }
  let shows_all_there = shows_all.get();
  let hidden = match shows_all_there {
    true => 0,
    false => files.len().saturating_sub(AT_FIRST),
  };
  let in_all = whole(worktrees.iter().map(|worktree| worktree.lost_in_all).sum()).max(files.len());
  let says = words.t_count("sheets.delete.lost", in_all);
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
      .child(line(&(in_all - AT_FIRST).to_string(), Size::Subhead, Shade::Soft))
      .on_click(move |_| shows_all.set(true));
    drawn.push(more.into());
  }
  // Only the first of very many are told.
  if shows_all_there && in_all > files.len() {
    let more = words.t_count("sheets.delete.and_more", in_all - files.len());
    let more = line(&more, Size::Subhead, Shade::Soft);
    let more = Row::new()
      .width(ALL)
      .height(TOUCH)
      .padding_horizontal(MARGIN)
      .align_items(Alignment::Center)
      .child(more);
    drawn.push(more.into());
  }
  vec![
    wrapped(&says, Size::Subhead, Shade::Attention).width(ALL).into(),
    rows(drawn),
  ]
}

fn whole(number: u64) -> usize {
  usize::try_from(number).unwrap_or(usize::MAX)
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
  let state = match whole(worktree.unmerged) {
    0 => words.t("sheets.delete.merged"),
    commits if works => words.t_count("sheets.delete.works_with_commits", commits),
    commits => words.t_count("sheets.delete.commits", commits),
  };
  let name = worktree
    .branch
    .as_deref()
    .map_or_else(|| words.t("sheets.delete.no_branch"), Into::into);
  let name = line(&name, Size::Subhead, Shade::Text)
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
