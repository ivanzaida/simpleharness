use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Memo};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::ui::{ButtonSize, Styled};
use simpleharness_link::settings::Change;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{icon_button_in_list, quiet, working};
use simpleharness_ui::dialog::says;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{note, section};
use simpleharness_ui::rows::{card, row};
use simpleharness_ui::theme::Space;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::projects;
use crate::settings::ALL;
use crate::settings::choice::{Choice, refused};
use crate::settings::lines::Lines;

#[derive(Clone, PartialEq)]
pub struct TrustedProps {
  pub project: String,
}

pub struct Trusted {
  desk: Desk,
  folders: Memo<Arc<[String]>>,
  adding: Errand,
  lines: Lines,
}

impl Component for Trusted {
  type Props = TrustedProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let project = ctx.props::<TrustedProps>().project.clone();
    let settings = desk.known.settings().clone();
    Self {
      desk,
      folders: ctx.memo(move || {
        settings.with(|settings| {
          let project = settings.project(&project);
          project
            .map(|project| project.trusted.as_slice().into())
            .unwrap_or_default()
        })
      }),
      adding: Errand::default(),
      lines: Lines::provide(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let TrustedProps { project } = ctx.props::<TrustedProps>().clone();
    let add = quiet(&words.t("general.add_folder")).size(ButtonSize::Sm);
    let add = match self.adding.is_busy() {
      true => working(add),
      false => add.icon("plus"),
    };
    let add = {
      let (desk, project, adding) = (self.desk.clone(), project.clone(), self.adding.clone());
      let adds = move || projects::trust(&desk, &project, &adding);
      add
        .id("add-folder")
        .ref_element(self.lines.adds().clone())
        .on_click(self.desk.keys.presses().once("add-folder", adds))
    };
    let folders = self.folders.get();
    let (folders, below) = match folders.is_empty() {
      true => {
        let nothing = card().padding(Space::Lg).child(says(&words.t("general.no_trusted")));
        (nothing, None)
      }
      false => {
        let folders = folders.iter().map(|folder| {
          let props = FolderProps {
            project: project.clone(),
            folder: folder.clone(),
          };
          ctx.mount_keyed::<Folder>(folder, props)
        });
        let folders = card().with_children(folders.collect::<Vec<_>>());
        (folders, Some(note(&words.t("general.trusted_says"))))
      }
    };
    let folders = Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Stretch)
      .with_children(refused(&words, self.adding.refused()))
      .child(folders.id("trusted-folders"));
    section(&words.t("general.trusted"), Some(add.into()), folders).with_children(below)
  }
}

#[derive(Clone, PartialEq)]
struct FolderProps {
  project: String,
  folder: String,
}

struct Folder {
  desk: Desk,
  is_left_out: Choice<bool>,
  lines: Lines,
  removes: ElementRef,
}

impl Component for Folder {
  type Props = FolderProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, lines, removes) = (Desk::of(ctx), Lines::of(ctx), ElementRef::new());
    let FolderProps { project, folder } = ctx.props::<FolderProps>();
    lines.are_led_to(folder, [removes.clone()]);
    Self {
      is_left_out: Choice::of(&desk, format!("trusts-{folder}-of-{project}")),
      desk,
      lines,
      removes,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    if self.is_left_out.or(false) {
      return Column::new();
    }
    let words = Words::of(ctx);
    let FolderProps { project, folder } = ctx.props::<FolderProps>().clone();
    let name = written_out(&folder).into_owned();
    let shown = row(&name).symbol("folder").tall();
    let id = format!("remove-folder-{folder}");
    let leaves_out = {
      let (settings, lines) = (self.desk.known.settings().clone(), self.lines.clone());
      let is_left_out = self.is_left_out.clone();
      move || {
        settings.with_untracked(|settings| {
          let trusted = settings.project(&project).map_or(&[][..], |project| &project.trusted);
          lines.leads_to_next(trusted.iter().skip_while(|other| **other != folder).skip(1));
        });
        let (project, folder) = (project.clone(), folder.clone());
        let change = Change::Distrust {
          project: project.clone(),
          folder: folder.clone(),
        };
        is_left_out.choose(true, change, move |settings| {
          let project = settings.project(&project);
          project.is_none_or(|project| !project.trusted.contains(&folder))
        });
      }
    };
    let cross = icon_button_in_list("x", &words.t("common.remove"))
      .describe("a11y_name", words.t_args("common.of.remove", [("name", &name)]))
      .id(&*id)
      .ref_element(self.removes.clone())
      .on_click(self.desk.keys.presses().once(&id, leaves_out));
    let why = self.is_left_out.refused(&words).map(|why| {
      Row::new()
        .padding_horizontal(Space::Sm)
        .padding_bottom(Space::Sm)
        .child(why)
    });
    Column::new().child(shown.cross(ctx, cross)).with_children(why)
  }
}
