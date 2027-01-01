use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_link::visible::written_out;

use super::servers::helps;
use super::{FIRST, OnPress, Press};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::{from_the_left, in_one_line};
use crate::rows::{card, card_heading, folding, row};
use crate::theme::Shade;
use crate::words;
use crate::worktree::Branch;

#[derive(Clone, PartialEq)]
pub struct OwnWorktree {
  /// Empty until it is made.
  pub path: Arc<str>,
  pub branch: Branch,
}

#[derive(Clone)]
pub struct Environment {
  /// `None` on this one.
  pub computer: Option<Arc<str>>,
  pub folder: Arc<str>,
  pub trusted: usize,
  pub branch: Option<Arc<str>>,
  /// Then its branch stands in the place of `branch`.
  pub worktree: Option<OwnWorktree>,
  /// The first one is named. `None` until it is known whether there are any.
  pub instructions: Option<Arc<[String]>>,
  pub on_press: OnPress,
}

impl PartialEq for Environment {
  fn eq(&self, other: &Self) -> bool {
    (&self.folder, self.trusted, &self.branch) == (&other.folder, other.trusted, &other.branch)
      && (&self.worktree, &self.instructions) == (&other.worktree, &other.instructions)
      && self.computer == other.computer
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Environment> for Element {
  fn from(card: Environment) -> Self {
    drawn(card, None, Vec::new())
  }
}

impl Environment {
  /// Each of them is or holds a [`Branch`] that is beside the chat, and has a key of its own. They render with the card.
  pub fn with_worktrees(self, shows_all: &Signal<bool>, worktrees: Vec<Element>) -> Element {
    drawn(self, Some(shows_all.clone()), worktrees)
  }
}

fn drawn(card: Environment, shows_all: Option<Signal<bool>>, worktrees: Vec<Element>) -> Element {
  let shown = Shown { card, shows_all };
  // With children it renders each time that whoever shows it does.
  match worktrees.is_empty() {
    true => Element::component_keyed::<EnvironmentCard>("environment", shown),
    false => Element::component_with::<EnvironmentCard>(shown, worktrees).key("environment"),
  }
}

#[derive(Clone)]
struct Shown {
  card: Environment,
  shows_all: Option<Signal<bool>>,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    let id = |own: &Self| own.shows_all.as_ref().map(Signal::id);
    self.card == other.card && id(self) == id(other)
  }
}

struct EnvironmentCard {
  folder: ElementRef,
  trusted: ElementRef,
  instructions: ElementRef,
  add_instructions: ElementRef,
  browser: ElementRef,
}

impl Component for EnvironmentCard {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self {
      folder: ElementRef::new(),
      trusted: ElementRef::new(),
      instructions: ElementRef::new(),
      add_instructions: ElementRef::new(),
      browser: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown {
      card: environment,
      shows_all,
    } = ctx.props::<Shown>().clone();
    let worktrees = shows_all.map(|shows_all| {
      let worktrees = ctx.children().to_vec();
      folding(ctx, "more-worktrees", &shows_all, FIRST, worktrees)
    });
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let once = |id: &str, press: Press, at: &ElementRef| {
      let (on_press, at) = (environment.on_press.clone(), at.clone());
      keys.presses().once(id, move || on_press(press.clone(), &at))
    };
    let (name, parent) = words::split_path(&environment.folder);
    let mut folder = row(&in_one_line(name))
      .id("project-folder")
      .symbol("folder")
      .ref_element(self.folder.clone())
      .on_click(once("project-folder", Press::Project, &self.folder));
    folder = match &environment.worktree {
      Some(OwnWorktree { path, .. }) => {
        let folder = folder.detail(&*words.t("details.worktree"));
        if path.is_empty() {
          folder
        } else {
          folder.whole(in_one_line(path))
        }
      }
      None if parent.is_empty() => folder,
      None => folder.detail(in_one_line(parent)),
    };
    let computer = environment.computer.as_deref();
    let computer = computer.map(|name| row(&in_one_line(name)).id("computer").symbol("monitor"));
    let trusted = (environment.trusted > 0).then(|| {
      let says = words.t_count("details.trusted_folders", environment.trusted);
      row(&says)
        .id("trusted-folders")
        .symbol("folders")
        .ref_element(self.trusted.clone())
        .on_click(once("trusted-folders", Press::Project, &self.trusted))
    });
    let branch = match environment.worktree {
      Some(OwnWorktree { branch, .. }) => Some(Element::from(branch)),
      None => environment.branch.as_deref().map(|branch| {
        let branch = row(&in_one_line(branch)).id("branch").symbol("git-branch");
        branch.into()
      }),
    };
    let instructions = row(&words.t("details.instructions"))
      .id("instructions")
      .symbol("sticky-note");
    let instructions = match environment.instructions.as_deref() {
      None => instructions,
      Some([]) => {
        let add = helps(&words.t("details.add_instructions"), Shade::Soft)
          .id("add-instructions")
          .ref_element(self.add_instructions.clone())
          .on_click(once("add-instructions", Press::AddInstructions, &self.add_instructions));
        instructions.help(add)
      }
      Some([first, others @ ..]) => {
        let (name, _) = words::split_path(first);
        let instructions = instructions.ref_element(self.instructions.clone()).on_click(once(
          "instructions",
          Press::Instructions,
          &self.instructions,
        ));
        if others.is_empty() {
          instructions.detail(in_one_line(name))
        } else {
          let all: Vec<_> = [first]
            .into_iter()
            .chain(others)
            .map(|path| written_out(path))
            .collect();
          let first = [("first", in_one_line(name))];
          let detail = words.t_count_args("details.more_instructions", others.len(), first);
          instructions
            .detail(from_the_left(detail.to_string()))
            .whole(all.join("\n"))
        }
      }
    };
    let browser = row(&words.t("browser.title"))
      .id("open-browser")
      .symbol("globe")
      .note(&*words.t("details.open_browser"))
      .ref_element(self.browser.clone())
      .on_click(once("open-browser", Press::Browser, &self.browser));
    card()
      .child(card_heading(&words.t("details.environment")))
      .with_children(computer)
      .child(folder)
      .with_children(trusted)
      .with_children(branch)
      .with_children(worktrees)
      .child(instructions)
      .child(browser)
  }
}
