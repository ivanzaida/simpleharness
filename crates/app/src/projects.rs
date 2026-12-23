//! Adding a project, trusting a folder, and removing a project.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_link::project::Folder;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;

/// Lets the person choose a folder and makes it a project, which is then shown with a new chat. The errand belongs to
/// whoever has the button: it is busy meanwhile, and says why the folder was refused.
pub fn add(_desk: &Desk, _errand: &Errand) {}

/// Lets the person choose a folder that this project is to trust. The errand as with [`add`].
pub fn trust(_desk: &Desk, _project: &str, _errand: &Errand) {}

#[derive(Clone, PartialEq)]
pub struct FolderQuestionProps {
  pub opened: Opened,
  pub folder: Folder,
  /// The project that is to trust it. Without one it is to become a project itself.
  pub trusted_by: Option<String>,
}

/// The question whether a whole drive, or the person's own folder, is really meant.
pub struct FolderQuestion;

impl Component for FolderQuestion {
  type Props = FolderQuestionProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[derive(Clone, PartialEq)]
pub struct RemoveProjectProps {
  pub opened: Opened,
  /// Its folder.
  pub project: String,
}

/// The question before a project is removed from the list.
pub struct RemoveProject;

impl Component for RemoveProject {
  type Props = RemoveProjectProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
