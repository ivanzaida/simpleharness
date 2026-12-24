use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::Column;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::MenuItem;
use simpleharness_link::messages::{Ask, Refusal, With};
use simpleharness_link::settings::{Account, AgentKind, Change};
use simpleharness_ui::accounts::AccountRow;
use simpleharness_ui::controls::Rename;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Menu, item, menu};
use simpleharness_ui::signals::{self, set};
use simpleharness_ui::words::effort;

use super::group::OnPress;
use super::stands::{Stands, press};
use crate::chat::models::{ModelMenu, ModelMenuProps};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Dialog;

const ALL: Dimension = Dimension::Pct(100.0);
const MENU: f32 = 200.0;
const UNTIL_THE_NEWS: Duration = Duration::from_secs(1);

#[derive(Clone, PartialEq)]
pub struct AccountLineProps {
  pub account: Account,
  pub is_first: bool,
}

pub struct AccountLine {
  desk: Desk,
  stands: Memo<Stands>,
  model: Memo<Option<String>>,
  models: Handle,
  options: Handle,
  is_renamed: Signal<bool>,
  names: Errand,
  changes: Errand,
  on_press: OnPress,
  on_choose: Arc<dyn Fn(With) + Send + Sync>,
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
}

impl Component for AccountLine {
  type Props = AccountLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, id) = (Desk::of(ctx), ctx.props::<AccountLineProps>().account.id.clone());
    let (is_renamed, names, changes) = (Signal::new(false), Errand::default(), Errand::default());
    let model = {
      let (known, id) = (desk.known.clone(), id.clone());
      ctx.memo(move || known.model_name(&id, None))
    };
    let on_press = {
      let (desk, changes, id) = (desk.clone(), changes.clone(), id.clone());
      Arc::new(move |help| {
        changes.forget();
        press(&desk, &id, help);
      })
    };
    let on_choose = {
      let (desk, changes, account) = (desk.clone(), changes.clone(), id.clone());
      Arc::new(move |With { model, effort, .. }| {
        let account = account.clone();
        let change = Change::AccountModel { account, model, effort };
        changes.ask(&desk, Ask::Change(change), drop);
      })
    };
    let save = {
      let (desk, names, is_renamed) = (desk.clone(), names.clone(), is_renamed.clone());
      let id = id.clone();
      Arc::new(move |name| {
        let is_renamed = is_renamed.clone();
        names.run(&desk, renames(&desk, &id, name), move |()| set(&is_renamed, false));
      })
    };
    let cancel = {
      let (names, is_renamed) = (names.clone(), is_renamed.clone());
      Arc::new(move || {
        names.forget();
        set(&is_renamed, false);
      })
    };
    Self {
      stands: Stands::watched(ctx, &desk, &id),
      desk,
      model,
      models: Handle::new(ctx),
      options: Handle::new(ctx),
      is_renamed,
      names,
      changes,
      on_press,
      on_choose,
      save,
      cancel,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AccountLineProps { account, is_first } = ctx.props::<AccountLineProps>().clone();
    let (words, stands) = (Words::of(ctx), self.stands.get());
    let has_model = stands.helps.is_none();
    let models = has_model.then(|| {
      let props = ModelMenuProps {
        handle: self.models.clone(),
        chosen: With {
          account: account.id.clone(),
          model: account.model.clone(),
          effort: account.effort.clone(),
        },
        on_choose: self.on_choose.clone(),
      };
      ctx.mount_keyed::<ModelMenu>("models", props)
    });
    let (is_renamed, name) = (self.is_renamed.get(), self.names.refused());
    let name = name.map(|refusal| refusal.told.sentence);
    let refused = self.changes.refused().map(|refusal| refusal.told.sentence);
    let row = AccountRow {
      id: account.id.as_str().into(),
      name: account.name.clone(),
      said: Some(stands.said(&account, &self.desk.clock, &words)),
      helps: stands.helps,
      is_busy: false,
      model: has_model.then(|| (self.begins_with(&account, &words), self.models.clone())),
      options: self.options.clone(),
      renames: is_renamed.then(|| Rename {
        id: format!("name-{}", account.id).into(),
        label: words.t("agents.name_of_the_account"),
        name: account.name.as_str().into(),
        width: 0.0,
        refused: name.as_deref().map(Into::into),
        beside: true,
        save: self.save.clone(),
        cancel: self.cancel.clone(),
      }),
      refused: refused.or(name.filter(|_| !is_renamed)).or(stands.sign_in_refused),
      on_press: self.on_press.clone(),
    };
    Column::new()
      .width(ALL)
      .child(row)
      .child(self.options(&account, is_first, &words))
      .with_children(models)
  }
}

impl AccountLine {
  fn begins_with(&self, account: &Account, words: &Words) -> String {
    let model = self.model.get();
    let model = model.unwrap_or_else(|| words.t("agents.default_model").to_string());
    match account.effort.as_deref().map(effort) {
      Some(effort) => words
        .t_args("agents.model_and_effort", [("model", &*model), ("effort", effort)])
        .to_string(),
      None => model,
    }
  }

  fn options(&self, account: &Account, is_first: bool, words: &Words) -> Menu {
    let id = &account.id;
    let rename = {
      let (names, changes, is_renamed) = (self.names.clone(), self.changes.clone(), self.is_renamed.clone());
      item(&words.t("common.rename"))
        .id(format!("rename-{id}"))
        .on_select(move || {
          names.forget();
          changes.forget();
          set(&is_renamed, true);
        })
    };
    let put_first = (!is_first).then(|| {
      let (desk, changes, account) = (self.desk.clone(), self.changes.clone(), id.clone());
      item(&words.t("agents.put_first"))
        .id(format!("put-first-{id}"))
        .on_select(move || {
          let account = account.clone();
          changes.ask(&desk, Ask::Change(Change::MoveAccount { account, to: 0 }), drop);
        })
    });
    let key = matches!(account.agent, AgentKind::Api { .. }).then(|| {
      let label = match account.key {
        Some(_) => words.t("common.replace_key"),
        None => words.t("common.add_key"),
      };
      self.opens(&label, format!("key-{id}"), Dialog::Key { account: id.clone() })
    });
    let remove = self.opens(
      &words.t("agents.remove_account"),
      format!("remove-{id}"),
      Dialog::RemoveAccount { account: id.clone() },
    );
    menu(&self.options)
      .placement(Placement::BottomEnd)
      .width(MENU)
      .item(rename)
      .items(put_first)
      .items(key)
      .separator()
      .item(remove)
  }

  fn opens(&self, label: &str, id: String, dialog: Dialog) -> MenuItem {
    let dialogs = self.desk.dialogs.clone();
    item(label).id(id).on_select(move || dialogs.open(dialog.clone()))
  }
}

/// The news of the new name come after the answer. Without them the old one would stand there once more for a moment. If the
/// runner makes the old name of what was typed, there are none.
fn renames(desk: &Desk, account: &str, name: String) -> impl Future<Output = Result<(), Refusal>> + Send + use<> {
  let (known, clock, account) = (desk.known.clone(), desk.clock.clone(), account.to_owned());
  let before = known.settings().get_untracked();
  let before = before.account(&account).map(|own| own.name.clone());
  async move {
    let change = Change::RenameAccount {
      account: account.clone(),
      name,
    };
    known.ask(Ask::Change(change)).await?;
    let is_told = signals::until(known.settings(), move |settings| {
      settings.account(&account).map(|own| &own.name) != before.as_ref()
    });
    tokio::select! {
      () = is_told => {}
      () = clock.after(UNTIL_THE_NEWS) => {}
    }
    Ok(())
  }
}
