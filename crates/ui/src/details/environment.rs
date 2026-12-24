use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::visible::written_out;

use super::servers::helps;
use super::{OnPress, Press};
use crate::keys::Keys;
use crate::pane::{from_the_left, in_one_line};
use crate::rows::{card, card_heading, row};
use crate::theme::Shade;
use crate::words;

#[derive(Clone)]
pub struct Environment {
  pub folder: Arc<str>,
  pub trusted: usize,
  pub branch: Option<Arc<str>>,
  /// The first one is named. `None` until it is known whether there are any.
  pub instructions: Option<Arc<[String]>>,
  pub on_press: OnPress,
}

impl PartialEq for Environment {
  fn eq(&self, other: &Self) -> bool {
    (&self.folder, self.trusted, &self.branch) == (&other.folder, other.trusted, &other.branch)
      && self.instructions == other.instructions
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Environment> for Element {
  fn from(card: Environment) -> Self {
    Element::component_keyed::<EnvironmentCard>("environment", card)
  }
}

struct EnvironmentCard;

impl Component for EnvironmentCard {
  type Props = Environment;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let environment = ctx.props::<Environment>().clone();
    let keys = Keys::of(ctx);
    let once = |id: &str, press: Press| {
      let on_press = environment.on_press.clone();
      keys.presses().once(id, move || on_press(press.clone()))
    };
    let (name, parent) = words::split_path(&environment.folder);
    let mut folder = row(&in_one_line(name))
      .id("project-folder")
      .symbol("folder")
      .on_click(once("project-folder", Press::Project));
    if !parent.is_empty() {
      folder = folder.detail(in_one_line(parent));
    }
    let trusted = (environment.trusted > 0).then(|| {
      let says = words::count(environment.trusted, "trusted folder", "trusted folders");
      row(&says)
        .id("trusted-folders")
        .symbol("folders")
        .on_click(once("trusted-folders", Press::Project))
    });
    let branch = environment.branch.as_deref();
    let branch = branch.map(|branch| row(&in_one_line(branch)).id("branch").symbol("git-branch"));
    let instructions = row("Instructions").id("instructions").symbol("sticky-note");
    let instructions = match environment.instructions.as_deref() {
      None => instructions,
      Some([]) => {
        let add = helps("Add", Shade::Soft)
          .id("add-instructions")
          .on_click(once("add-instructions", Press::AddInstructions));
        instructions.control(add)
      }
      Some([first, others @ ..]) => {
        let (name, _) = words::split_path(first);
        let instructions = instructions.on_click(once("instructions", Press::Instructions));
        if others.is_empty() {
          instructions.detail(in_one_line(name))
        } else {
          let all: Vec<_> = [first]
            .into_iter()
            .chain(others)
            .map(|path| written_out(path))
            .collect();
          let detail = format!("{}, {} more", in_one_line(name), words::grouped(others.len()));
          instructions.detail(from_the_left(detail)).whole(all.join("\n"))
        }
      }
    };
    card()
      .child(card_heading("Environment"))
      .child(folder)
      .with_children(trusted)
      .with_children(branch)
      .child(instructions)
  }
}
