use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_link::project::Folder;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;

pub fn add(_desk: &Desk, _errand: &Errand) {}

pub fn trust(_desk: &Desk, _project: &str, _errand: &Errand) {}

#[derive(Clone, PartialEq)]
pub struct FolderQuestionProps {
  pub opened: Opened,
  pub folder: Folder,
  /// `None` if the folder is to become a project itself.
  pub trusted_by: Option<String>,
}

pub struct FolderQuestion;

impl Component for FolderQuestion {
  type Props = FolderQuestionProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("folder-question")
  }
}

#[derive(Clone, PartialEq)]
pub struct RemoveProjectProps {
  pub opened: Opened,
  pub project: String,
}

pub struct RemoveProject;

impl Component for RemoveProject {
  type Props = RemoveProjectProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new().id("remove-project")
  }
}
