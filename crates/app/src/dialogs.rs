//! Shows what lies over the window: for each kind of [`Dialog`] the component that belongs to it.

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

use crate::chat::picture::{PictureOver, PictureOverProps};
use crate::chats::delete::{DeleteChat, DeleteChatProps};
use crate::chats::search::{Search, SearchProps};
use crate::closing::{Closing, ClosingProps};
use crate::desk::Desk;
use crate::place::{Dialog, Opened};
use crate::projects::{FolderQuestion, FolderQuestionProps, RemoveProject, RemoveProjectProps};
use crate::settings::accounts::{
  AddAccount, AddAccountProps, AddApi, AddApiProps, EditApi, EditApiProps, KeyOf, KeyOfProps,
};
use crate::settings::agents::{RemoveAccount, RemoveAccountProps};
use crate::settings::server_form::{ServerForm, ServerFormProps};
use crate::settings::servers::{RemoveServer, RemoveServerProps};

/// It is in the window once, behind everything else.
pub struct Host {
  desk: Desk,
}

impl Component for Host {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let open = self.desk.dialogs.all().get();
    Column::new().with_children(open.iter().map(|opened| show(ctx, opened.clone())))
  }
}

fn show(ctx: &mut Ctx, opened: Opened) -> Element {
  let key = &opened.number().to_string();
  match opened.dialog().clone() {
    Dialog::Folder { folder, trusted_by } => {
      let props = FolderQuestionProps {
        opened,
        folder,
        trusted_by,
      };
      ctx.mount_keyed::<FolderQuestion>(key, props)
    }
    Dialog::RemoveProject { project } => ctx.mount_keyed::<RemoveProject>(key, RemoveProjectProps { opened, project }),
    Dialog::Search => ctx.mount_keyed::<Search>(key, SearchProps { opened }),
    Dialog::DeleteChat { chat } => ctx.mount_keyed::<DeleteChat>(key, DeleteChatProps { opened, chat }),
    Dialog::Picture { pictures, at } => ctx.mount_keyed::<PictureOver>(key, PictureOverProps { opened, pictures, at }),
    Dialog::RemoveAccount { account } => ctx.mount_keyed::<RemoveAccount>(key, RemoveAccountProps { opened, account }),
    Dialog::AddAccount { agent } => ctx.mount_keyed::<AddAccount>(key, AddAccountProps { opened, agent }),
    Dialog::Key { account } => {
      let account = Some(account);
      ctx.mount_keyed::<KeyOf>(key, KeyOfProps { opened, account })
    }
    Dialog::DeepSeekKey => ctx.mount_keyed::<KeyOf>(key, KeyOfProps { opened, account: None }),
    Dialog::AddApi => ctx.mount_keyed::<AddApi>(key, AddApiProps { opened }),
    Dialog::EditApi { name } => ctx.mount_keyed::<EditApi>(key, EditApiProps { opened, name }),
    Dialog::RemoveServer { server } => ctx.mount_keyed::<RemoveServer>(key, RemoveServerProps { opened, server }),
    Dialog::Server { server } => ctx.mount_keyed::<ServerForm>(key, ServerFormProps { opened, server }),
    Dialog::Closing => ctx.mount_keyed::<Closing>(key, ClosingProps { opened }),
  }
}
