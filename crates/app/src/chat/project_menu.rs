use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Effect;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, item};
use simpleharness_ui::under_box::{Opens, project, project_menu};
use simpleharness_ui::words;

use crate::chat::after_choice::AfterChoice;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Choosing, OpenChat};
use crate::place::Place;
use crate::projects;

#[derive(Clone, PartialEq)]
pub struct ProjectMenuProps {
  pub chat: OpenChat,
  pub handle: Handle,
}

pub struct ProjectMenu {
  desk: Desk,
  adds: Errand,
  after_choice: AfterChoice,
  _refused: Effect,
}

impl Component for ProjectMenu {
  type Props = ProjectMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ProjectMenuProps { chat, handle } = ctx.props::<ProjectMenuProps>().clone();
    let after_choice = AfterChoice::new(&desk, &chat, &handle);
    let adds = Errand::default();
    // The menu is closed long before a folder is chosen, so nobody would read it there.
    let refused = {
      let adds = adds.clone();
      Effect::new(move || {
        if let Some(refusal) = adds.refused() {
          chat.chose(Choosing::Folder, Err(refusal));
          adds.forget();
        }
      })
    };
    Self {
      desk,
      adds,
      after_choice,
      _refused: refused,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ProjectMenuProps { chat, handle } = ctx.props::<ProjectMenuProps>().clone();
    let menu = project_menu(&handle, Opens::Below).id("project-menu");
    if !handle.is_open() {
      return menu;
    }
    let settings = self.desk.known.settings().get();
    let now = chat.project.get();
    let lines = settings.projects.iter().map(|own| {
      let (name, folder) = words::split_path(&own.folder);
      let (desk, to, then) = (self.desk.clone(), own.folder.clone(), self.after_choice.chosen());
      project(name, folder)
        .id(format!("choose-project-{}", own.folder))
        .key(own.folder.as_str())
        .checked(now.as_ref() == Some(&own.folder))
        .on_select(move || {
          choose(&desk, &to);
          then();
        })
    });
    let menu = match settings.projects.is_empty() {
      true => menu,
      false => menu.lines(lines).separator(),
    };
    let (desk, adds) = (self.desk.clone(), self.adds.clone());
    let add = item(&Words::of(ctx).t("under_box.add_project"))
      .id("choose-new-project")
      .icon("plus")
      .disabled(adds.is_busy())
      .on_select(move || projects::add_for_draft(&desk, &adds));
    menu.item(add)
  }
}

fn choose(desk: &Desk, project: &str) {
  let now = desk.places.now().get_untracked();
  if matches!(now, Place::NewChat { .. }) {
    desk.known.move_new(project);
    let project = Some(project.to_owned());
    desk.places.becomes(&now, &Place::NewChat { project });
  }
}
