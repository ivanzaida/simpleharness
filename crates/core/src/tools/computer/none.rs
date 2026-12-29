//! Only on Windows can an agent use other programs yet, so no chat gets the tool here.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use simpleharness_link::chat::ChatId;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::tool::Tool;
use crate::conversation::{Chats, Programs};
use crate::hands::{Largest, Program};
use crate::process::Launch;
use crate::settings::SettingsStore;
use crate::work::on_screen::Stopped;

pub const NAME: &str = "computer";

#[derive(Clone, Debug)]
pub struct Start {
  pub program: PathBuf,
  pub arguments: Vec<OsString>,
}

impl Start {
  pub(crate) fn launch(&self) -> Launch {
    let folder = self.program.parent().unwrap_or(&self.program);
    Launch::new(self.program.clone(), folder).args(self.arguments.iter().cloned())
  }
}

#[derive(Default)]
pub struct Means {}

pub struct Computer {
  settings: Arc<SettingsStore>,
}

impl Computer {
  pub fn new(_: Means, _: Arc<Chats>, settings: Arc<SettingsStore>) -> (Arc<Self>, mpsc::UnboundedReceiver<Stopped>) {
    (Arc::new(Self { settings }), mpsc::unbounded_channel().1)
  }

  pub fn at_the_first_call(&self, _: impl FnOnce() -> JoinHandle<()> + Send + 'static) {}

  pub fn is_on(&self) -> bool {
    false
  }

  pub async fn close(&self) {}
}

#[derive(Clone)]
pub struct Access(#[allow(dead_code)] CancellationToken);

pub struct Chat(Arc<Computer>);

impl Chat {
  pub fn new(computer: Arc<Computer>, _: ChatId, _: Programs) -> Self {
    Self(computer)
  }

  pub fn access(&self) -> Option<Access> {
    self.0.settings.programs().map(Access)
  }

  pub fn tool(self: &Arc<Self>, _: Option<Largest>, _: Option<Access>) -> Option<Arc<dyn Tool>> {
    None
  }

  pub(crate) fn forget(&self) {}
}

pub(crate) fn is_same_program(one: &Program, other: &Program) -> bool {
  one == other
}
