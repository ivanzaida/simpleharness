use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Effect;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Menu, item};
use simpleharness_ui::under_box::{Opens, project, project_menu};
use simpleharness_ui::words;

use crate::chat::after_choice::AfterChoice;
use crate::computers::{Computers, names};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Choosing, OpenChat};
use crate::place::Place;
use crate::projects;
use crate::projects::all::{Project, used_last};
use crate::projects::folders_on;
use crate::way::Computer;

#[derive(Clone, PartialEq)]
pub struct ProjectMenuProps {
  pub chat: OpenChat,
  pub handle: Handle,
}

pub struct ProjectMenu {
  desk: Desk,
  computers: Computers,
  adds: Errand,
  adds_on: Arc<dyn Fn(&Desk) + Send + Sync>,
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
      computers: Computers::of_window(ctx),
      adds_on: {
        let adds = adds.clone();
        Arc::new(move |desk| projects::add_for_draft(desk, &adds))
      },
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
    let words = Words::of(ctx);
    let (projects, now) = (self.computers.projects().get(), chat.project.get());
    let lines = projects.iter().map(|own| {
      let (desk, to, then) = (self.desk.clone(), own.clone(), self.after_choice.chosen());
      let is_only_here = own.places.len() == 1 && own.on(Computer::THIS).is_some();
      let on = own.places.iter().filter_map(|place| self.computers.of(place.on));
      let detail = match is_only_here {
        true => words::split_path(&own.first().folder).1.into(),
        false => names::names(&words, &on.collect::<Vec<_>>()),
      };
      let is_now = now.as_deref().is_some_and(|now| own.is_at(desk.computer, now));
      project(&own.name, &detail)
        .id(format!("choose-project-{}", own.id))
        .key(&*own.id)
        .checked(is_now)
        .on_select(move || {
          if !is_now {
            choose(&desk, &to);
          }
          then();
        })
    });
    let menu = match projects.is_empty() {
      true => menu,
      false => menu.lines(lines).separator(),
    };
    if self.computers.others().with(|others| !others.is_empty()) {
      let menu = menu.heading(&words.t("under_box.add_project"));
      let adds = folders_on(&words, &self.computers, &self.adds_on);
      return adds.into_iter().fold(menu, Menu::item);
    }
    let (desk, adds) = (self.desk.clone(), self.adds.clone());
    let add = item(&words.t("under_box.add_project"))
      .id("choose-new-project")
      .icon("plus")
      .disabled(adds.is_busy())
      .on_select(move || projects::add_for_draft(&desk, &adds));
    menu.item(add)
  }
}

fn choose(desk: &Desk, project: &Project) {
  let now = desk.places.now().get_untracked();
  if !matches!(now, Place::NewChat { .. }) {
    return;
  }
  let Some((chosen, folder)) = used_last(&desk.all(), project) else {
    return;
  };
  if chosen != *desk {
    return projects::begin_chat(&chosen, &folder);
  }
  desk.known.move_new(&folder);
  let project = Some(folder.to_string());
  desk.places.becomes(&now, &Place::NewChat { project });
}
