use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::dialogs;

use crate::chat::going_back::{GoBack, GoBackProps};
use crate::chat::picture::{PictureOver, PictureOverProps};
use crate::chats::delete::{DeleteChat, DeleteChatProps};
use crate::chats::release_file::{ReleaseFile, ReleaseFileProps};
use crate::chats::remove_worktree::{RemoveWorktree, RemoveWorktreeProps};
use crate::chats::search::{Search, SearchProps};
use crate::closing::{Closing, ClosingProps};
use crate::desk::Desk;
use crate::place::{Dialog, Opened};
use crate::projects::{
  ChooseFolder, ChooseFolderProps, FolderQuestion, FolderQuestionProps, RemoveProject, RemoveProjectProps,
};
use crate::settings::accounts::{
  AddAccount, AddAccountProps, AddApi, AddApiProps, EditApi, EditApiProps, KeyOf, KeyOfProps,
};
use crate::settings::agents::{Install, InstallThere, RemoveAccount, RemoveAccountProps};
use crate::settings::devices::{
  AddDevice, AddDeviceProps, ConnectToRelay, ConnectToRelayProps, DisconnectRelay, NamePhone, NamePhoneProps, OfRelay,
  RemoveDevice, RemoveDeviceProps,
};
use crate::settings::secrets::{RemoveSecret, RemoveSecretProps, SecretForm, SecretFormProps};
use crate::settings::server_form::{ServerForm, ServerFormProps};
use crate::settings::servers::import::{ImportServers, ImportServersProps};
use crate::settings::servers::{RemoveServer, RemoveServerProps};
use crate::storage::{self, DataNotMoved, MoveData, MoveDataWaits, MovingData, OfMove, OfMoving, OfNotMoved};
use crate::updates::{OfUpdate, OfWaiting, UpdateWaits, WhatChanged, WhatIsNew};

impl dialogs::Dialog for Dialog {
  fn dims(&self) -> bool {
    !matches!(self, Self::Search)
  }

  fn draw(ctx: &mut Ctx, opened: Opened) -> Element {
    let key = &opened.number().to_string();
    match opened.dialog().clone() {
      Dialog::Install { .. } if Desk::of(ctx).known.elsewhere().is_some() => {
        ctx.mount_keyed::<InstallThere>(key, opened)
      }
      Dialog::Install { .. } => ctx.mount_keyed::<Install>(key, opened),
      Dialog::Folder {
        folder,
        trusted_by,
        takes_draft,
      } => {
        let props = FolderQuestionProps {
          opened,
          folder,
          trusted_by,
          takes_draft,
        };
        ctx.mount_keyed::<FolderQuestion>(key, props)
      }
      Dialog::ChooseFolder {
        trusted_by,
        takes_draft,
      } => {
        let props = ChooseFolderProps {
          opened,
          trusted_by,
          takes_draft,
        };
        ctx.mount_keyed::<ChooseFolder>(key, props)
      }
      Dialog::RemoveProject { project } => {
        ctx.mount_keyed::<RemoveProject>(key, RemoveProjectProps { opened, project })
      }
      Dialog::Search => ctx.mount_keyed::<Search>(key, SearchProps { opened }),
      Dialog::DeleteChat { chat } => ctx.mount_keyed::<DeleteChat>(key, DeleteChatProps { opened, chat }),
      Dialog::ReleaseFile { file } => ctx.mount_keyed::<ReleaseFile>(key, ReleaseFileProps { opened, file }),
      Dialog::RemoveWorktree { worktree, chat } => {
        let props = RemoveWorktreeProps { opened, worktree, chat };
        ctx.mount_keyed::<RemoveWorktree>(key, props)
      }
      Dialog::GoBack { chat, before } => ctx.mount_keyed::<GoBack>(key, GoBackProps { opened, chat, before }),
      Dialog::Picture { pictures, at } => {
        ctx.mount_keyed::<PictureOver>(key, PictureOverProps { opened, pictures, at })
      }
      Dialog::RemoveAccount { account } => {
        ctx.mount_keyed::<RemoveAccount>(key, RemoveAccountProps { opened, account })
      }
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
      Dialog::ImportServers { found } => ctx.mount_keyed::<ImportServers>(key, ImportServersProps { opened, found }),
      Dialog::Secret(secret) => ctx.mount_keyed::<SecretForm>(key, SecretFormProps { opened, secret }),
      Dialog::RemoveSecret { secret } => ctx.mount_keyed::<RemoveSecret>(key, RemoveSecretProps { opened, secret }),
      Dialog::Closing => ctx.mount_keyed::<Closing>(key, ClosingProps { opened }),
      Dialog::Update => ctx.mount_keyed::<WhatIsNew>(key, OfUpdate { opened }),
      Dialog::UpdateWaits { version } => ctx.mount_keyed::<UpdateWaits>(key, OfWaiting { opened, version }),
      Dialog::WhatChanged => ctx.mount_keyed::<WhatChanged>(key, OfUpdate { opened }),
      Dialog::MoveData { target } => ctx.mount_keyed::<MoveData>(key, OfMove { opened, target }),
      Dialog::MoveDataWaits { to } => ctx.mount_keyed::<MoveDataWaits>(key, storage::OfWaiting { opened, to }),
      Dialog::MovingData => ctx.mount_keyed::<MovingData>(key, OfMoving { opened }),
      Dialog::DataNotMoved { why } => ctx.mount_keyed::<DataNotMoved>(key, OfNotMoved { opened, why }),
      Dialog::ConnectToRelay { name } => ctx.mount_keyed::<ConnectToRelay>(key, ConnectToRelayProps { opened, name }),
      Dialog::AddDevice => ctx.mount_keyed::<AddDevice>(key, AddDeviceProps { opened }),
      Dialog::NamePhone { device, name, is_new } => {
        let props = NamePhoneProps {
          opened,
          device,
          name,
          is_new,
        };
        ctx.mount_keyed::<NamePhone>(key, props)
      }
      Dialog::RemoveDevice { device, name } => {
        let props = RemoveDeviceProps { opened, device, name };
        ctx.mount_keyed::<RemoveDevice>(key, props)
      }
      Dialog::DisconnectRelay { relay, name } => {
        ctx.mount_keyed::<DisconnectRelay>(key, OfRelay { opened, relay, name })
      }
    }
  }
}
