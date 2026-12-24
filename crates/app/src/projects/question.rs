use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::components::Text;
use lurq::node::Element;
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Type;
use simpleharness_ui::words::split_path;

use super::{choose, is_taken, take};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct FolderQuestionProps {
  pub opened: Opened,
  pub folder: Folder,
  /// `None` if the folder is to become a project itself.
  pub trusted_by: Option<String>,
}

pub struct FolderQuestion {
  desk: Desk,
  taking: Errand,
  choosing: Errand,
}

impl Component for FolderQuestion {
  type Props = FolderQuestionProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      taking: Errand::default(),
      choosing: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<FolderQuestionProps>().clone();
    let words = Words::of(ctx);
    let path = written_out(&props.folder.path).into_owned();
    let asks = match props.trusted_by {
      Some(_) => &TRUSTED,
      None => &PROJECT,
    };
    let whole = Whole::of(&props.folder);
    let (heading, danger) = asks.about(whole);
    let heading = match whole {
      Whole::Drive => words.t_args(heading, [("drive", &*written_out(split_path(&props.folder.path).0))]),
      _ => words.t(heading),
    };
    let (taking, choosing) = (self.taking.is_busy(), self.choosing.is_busy());
    let why = self.taking.refused().or(self.choosing.refused());
    let is_away = self.desk.known.is_away();
    let anyway = quiet(&words.t(asks.anyway))
      .id("folder-anyway")
      .loading(taking)
      .disabled(is_away || choosing)
      .on_click(self.takes(&props));
    let another = main(&words.t("sidebar.choose_another"))
      .id("folder-another")
      .loading(choosing)
      .disabled(is_away || taking)
      .on_click(self.chooses(&props));
    question(ctx, &props.opened, &heading)
      .id("folder-question")
      .child(Text::new(&path).variant(Type::Code.wrapped()))
      .child(says(&words.t(danger)))
      .child(says(&words.t(asks.anyway_says)))
      .children(why.map(|why| refused(&words.told(&why.told))))
      .footer(buttons([anyway, another]))
  }
}

impl FolderQuestion {
  fn takes(&self, props: &FolderQuestionProps) -> impl Fn(MouseEvent) + Send + Sync + 'static {
    let (desk, taking, choosing) = (self.desk.clone(), self.taking.clone(), self.choosing.clone());
    let FolderQuestionProps {
      opened,
      folder,
      trusted_by,
    } = props.clone();
    move |_| {
      choosing.forget();
      let (known, folder, of) = (desk.known.clone(), folder.path.clone(), trusted_by.clone());
      let (shows, opened, trusted_by) = (desk.clone(), opened.clone(), trusted_by.clone());
      let takes = async move { take(&known, folder, of).await };
      taking.run(&desk, takes, move |folder| {
        shows.dialogs.close(&opened);
        is_taken(&shows, &folder, trusted_by.as_deref());
        if trusted_by.is_none() {
          // The settings that are known here may not have the project yet, nor that its chats begin with asking.
          set(&shows.known.shown().get_untracked().chosen_mode, None);
        }
      });
    }
  }

  fn chooses(&self, props: &FolderQuestionProps) -> impl Fn(MouseEvent) + Send + Sync + 'static {
    let (desk, taking, choosing) = (self.desk.clone(), self.taking.clone(), self.choosing.clone());
    let (opened, trusted_by) = (props.opened.clone(), props.trusted_by.clone());
    move |_| {
      taking.forget();
      choose(&desk, &choosing, trusted_by.clone(), Some(opened.clone()));
    }
  }
}

#[derive(Clone, Copy, PartialEq)]
enum Whole {
  Drive,
  Share,
  OwnFolder,
  AroundOwnFolder,
}

impl Whole {
  fn of(folder: &Folder) -> Self {
    match folder.kind {
      FolderKind::Drive if folder.path.starts_with(r"\\") => Self::Share,
      FolderKind::Drive => Self::Drive,
      // The runner does not tell the person's own folder from one around it. Right below a drive is `C:\Users`.
      _ if !split_path(&folder.path).1.contains(['\\', '/']) => Self::AroundOwnFolder,
      _ => Self::OwnFolder,
    }
  }
}

struct Asks {
  drive: (&'static str, &'static str),
  share: (&'static str, &'static str),
  own_folder: (&'static str, &'static str),
  around_own_folder: (&'static str, &'static str),
  anyway: &'static str,
  anyway_says: &'static str,
}

static PROJECT: Asks = Asks {
  drive: ("sidebar.use.drive", "sidebar.use.drive_says"),
  share: ("sidebar.use.share", "sidebar.use.share_says"),
  own_folder: ("sidebar.use.own_folder", "sidebar.use.own_folder_says"),
  around_own_folder: ("sidebar.use.around_own_folder", "sidebar.use.own_folder_says"),
  anyway: "sidebar.use.anyway",
  anyway_says: "sidebar.use.anyway_says",
};

static TRUSTED: Asks = Asks {
  drive: ("sidebar.trust.drive", "sidebar.trust.drive_says"),
  share: ("sidebar.trust.share", "sidebar.trust.share_says"),
  own_folder: ("sidebar.trust.own_folder", "sidebar.trust.own_folder_says"),
  around_own_folder: ("sidebar.trust.around_own_folder", "sidebar.trust.own_folder_says"),
  anyway: "sidebar.trust.anyway",
  anyway_says: "sidebar.trust.anyway_says",
};

impl Asks {
  fn about(&self, whole: Whole) -> (&'static str, &'static str) {
    match whole {
      Whole::Drive => self.drive,
      Whole::Share => self.share,
      Whole::OwnFolder => self.own_folder,
      Whole::AroundOwnFolder => self.around_own_folder,
    }
  }
}
