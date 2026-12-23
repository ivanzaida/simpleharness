//! The settings, in place of the chat and with a sidebar of their own.

pub mod accounts;
pub mod agents;
pub mod general;
pub mod project;
pub mod server_form;
pub mod servers;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::place::Page;
use crate::settings::agents::AgentsPage;
use crate::settings::general::GeneralPage;
use crate::settings::project::{ProjectPage, ProjectPageProps};
use crate::settings::servers::ServersPage;

/// The way back to the chats, and the pages.
pub struct SettingsSidebar;

impl Component for SettingsSidebar {
  type Props = ();

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _ctx: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}

#[derive(Clone, PartialEq)]
pub struct SettingsProps {
  pub page: Page,
}

/// The page that is shown.
pub struct Settings;

impl Component for Settings {
  type Props = SettingsProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let page = match ctx.props::<SettingsProps>().page.clone() {
      Page::General => ctx.mount_keyed::<GeneralPage>("general", ()),
      Page::Agents => ctx.mount_keyed::<AgentsPage>("agents", ()),
      Page::Servers => ctx.mount_keyed::<ServersPage>("servers", ()),
      Page::Project(folder) => ctx.mount_keyed::<ProjectPage>(&folder.clone(), ProjectPageProps { folder }),
    };
    Column::new().flex(1.0).min_width(0.0).child(page)
  }
}
