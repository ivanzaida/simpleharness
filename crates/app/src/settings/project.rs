mod trusted;

use std::sync::{Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Column, Row};
use lurq::core::{Effect, Memo, Signal};
use lurq::node::Element;
use lurq::ui::{MenuItem, Styled};
use simpleharness_link::approval::Mode;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::settings::{Change, Project};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::dialog::says;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{self, Handle, Menu, item};
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::notice;
use simpleharness_ui::page::{heading, section, setting, settings};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::under_box;
use simpleharness_ui::words::mode_symbol;
use tokio_util::task::AbortOnDropHandle;

use self::trusted::{Trusted, TrustedProps};
use crate::desk::Desk;
use crate::place::Dialog;
use crate::settings::choice::{Choice, closes_without_a_runner, with_menu, with_refusal};
use crate::settings::general::{MODES, id_of};
use crate::settings::secrets::{Secrets, SecretsProps};
use crate::settings::start_with::StartWith;

#[derive(Clone, PartialEq)]
pub struct ProjectPageProps {
  pub folder: String,
}

pub struct ProjectPage {
  desk: Desk,
  is_there: Memo<bool>,
  why_not_opened: Signal<Option<Refusal>>,
}

impl Component for ProjectPage {
  type Props = ProjectPageProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let folder = ctx.props::<ProjectPageProps>().folder.clone();
    let settings = desk.known.settings().clone();
    let why_not_opened = Signal::new(None);
    ctx.on_effect(looks_for(&desk, &folder, &why_not_opened));
    Self {
      desk,
      is_there: ctx.memo(move || settings.with(|settings| settings.project(&folder).is_some())),
      why_not_opened,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let folder = ctx.props::<ProjectPageProps>().folder.clone();
    let project = Project {
      folder: folder.clone(),
      ..Project::default()
    };
    let name = written_out(project.name());
    let heading = heading(&name, &written_out(&folder), None);
    let page = Column::new().spacing(Space::Xl);
    if !self.is_there.get() {
      return page.child(heading).child(says(&words.t("general.no_project")));
    }
    let remove = {
      let (dialogs, project) = (self.desk.dialogs.clone(), folder.clone());
      let removes = move || {
        dialogs.open(Dialog::RemoveProject {
          project: project.clone(),
        });
      };
      quiet(&words.t("common.remove"))
        .id("remove-from-list")
        .describe("a11y_name", words.t_args("common.of.remove", [("name", &name)]))
        .on_click(self.desk.keys.presses().once("remove-from-list", removes))
    };
    let remove = setting(
      &words.t("general.remove_project"),
      &words.t("general.remove_project_says"),
      remove,
    );
    let why = self.why_not_opened.get();
    page
      .child(
        come_and_go("heading")
          .gap(Space::Xl)
          .row("heading", heading)
          .row_if("failed", why.map(|why| notice::failed(ctx, &words.told(&why.told), []))),
      )
      .child(ctx.mount::<Trusted>(TrustedProps {
        project: folder.clone(),
      }))
      .child(ctx.mount::<Secrets>(SecretsProps {
        project: Some(folder.clone()),
      }))
      .child(ctx.mount::<NewChats>(NewChatsProps {
        project: folder.clone(),
      }))
      .child(ctx.mount_keyed::<super::scripts::Scripts>(&folder, Some(folder.clone())))
      .child(settings([remove]).key("remove"))
  }
}

const CANNOT_BE_USED: [&str; 3] = [
  "project.folder_gone",
  "project.not_opened",
  "project.not_opened_on_a_mac",
];

/// Again whenever the window comes to the front, for the folder is put back outside the app.
fn looks_for(desk: &Desk, folder: &str, why: &Signal<Option<Refusal>>) -> impl Fn() + Send + Sync + 'static {
  let (desk, folder, why) = (desk.clone(), folder.to_owned(), why.clone());
  let looking = Mutex::new(None);
  move || {
    let (is_in_front, has_a_runner) = (desk.places.in_front().get(), desk.known.is_there());
    if !(is_in_front && has_a_runner) {
      return;
    }
    let (known, ask, why) = (desk.known.clone(), Ask::Surroundings(folder.clone()), why.clone());
    let looks = desk.runtime().spawn(async move {
      match known.ask(ask).await {
        Ok(_) => set(&why, None),
        Err(refusal) if CANNOT_BE_USED.contains(&&*refusal.told.key) => {
          set(&why, Some(refusal));
        }
        Err(_) => {}
      }
    });
    *looking.lock().unwrap_or_else(PoisonError::into_inner) = Some(AbortOnDropHandle::new(looks));
  }
}

#[derive(Clone, PartialEq)]
struct NewChatsProps {
  project: String,
}

struct NewChats {
  start_with: StartWith,
  modes: Memo<Modes>,
  choice: Choice<Option<Mode>>,
  menu: Handle,
  _closes: Effect,
}

#[derive(Clone, Copy, PartialEq)]
struct Modes {
  general: Mode,
  own: Option<Mode>,
}

impl Component for NewChats {
  type Props = NewChatsProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let project = ctx.props::<NewChatsProps>().project.clone();
    let (all, menu) = (desk.known.settings().clone(), Handle::new(ctx));
    let choice = Choice::of(&desk, format!("mode-of-{project}"));
    Self {
      start_with: StartWith::new(ctx, &desk, Some(project.clone())),
      modes: ctx.memo(move || {
        all.with(|settings| Modes {
          general: settings.general.mode,
          own: settings.project(&project).and_then(|project| project.mode),
        })
      }),
      choice,
      _closes: closes_without_a_runner(&desk, &menu),
      menu,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let project = ctx.props::<NewChatsProps>().project.clone();
    let rows = settings([self.start_with.setting(&words), self.mode(&words, &project)]);
    let section = section(&words.t("general.new_chats_in_project"), None, rows);
    with_refusal(section, self.start_with.refused(&words)).row_if("mode-refused", self.choice.refused(&words))
  }
}

impl NewChats {
  fn mode(&self, words: &Words, project: &str) -> Row {
    let Modes { general, own } = self.modes.get();
    let own = self.choice.or(own);
    let (title, now) = (words.t("general.mode"), words.mode(general));
    let (button, note) = match own {
      Some(own) => (words.mode(own), None),
      None => (
        words.t("general.same_as_general"),
        Some(words.t_args("general.now_mode", [("mode", now)])),
      ),
    };
    let button = self.menu.on(menu_button(&button)).id("mode");
    let menu = self.menu(words, project, general, own);
    setting(&title, note.as_deref().unwrap_or(""), with_menu(&title, button, menu))
  }

  fn menu(&self, words: &Words, project: &str, general: Mode, chosen: Option<Mode>) -> Menu {
    let same = item(&words.t("general.same_as_general"))
      .icon("settings-2")
      .detail(&words.mode(general))
      .checked(chosen.is_none());
    let modes = MODES.map(|this| {
      let line =
        menu::choice(mode_symbol(this), &words.mode(this), &words.mode_says(this)).checked(chosen == Some(this));
      self.chooses(line, project, Some(this)).id(id_of(this))
    });
    menu::menu(&self.menu)
      .id("mode-menu")
      .placement(Placement::BottomEnd)
      .width(under_box::MODES)
      .item(self.chooses(same, project, None).id("mode-general"))
      .separator()
      .items(modes)
  }

  fn chooses(&self, item: MenuItem, project: &str, mode: Option<Mode>) -> MenuItem {
    let (choice, project) = (self.choice.clone(), project.to_owned());
    item.disabled(self.choice.is_busy()).on_select(move || {
      let project = project.clone();
      let change = Change::ProjectMode {
        project: project.clone(),
        mode,
      };
      choice.choose(mode, change, move |settings| {
        settings.project(&project).is_none_or(|project| project.mode == mode)
      });
    })
  }
}
