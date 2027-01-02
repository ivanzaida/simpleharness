use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::Column;
use lurq::core::{Effect, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::MenuItem;
use simpleharness_link::messages::{Ask, Refusal, With};
use simpleharness_link::settings::{Account, AgentKind, Change};
use simpleharness_ui::accounts::{AccountRow, Help};
use simpleharness_ui::controls::Rename;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Menu, item, menu};
use simpleharness_ui::signals::set;

use super::group::OnPress;
use super::stands::{Stands, press};
use crate::chat::models::{ModelMenu, ModelMenuProps};
use crate::computers::key_on;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Dialog;
use crate::settings::choice::{Choice, closes_without_a_runner};
use crate::settings::lines::Lines;

const ALL: Dimension = Dimension::Pct(100.0);
const MENU: f32 = 200.0;

#[derive(Clone, PartialEq)]
pub struct AccountLineProps {
  pub account: Account,
  pub is_first: bool,
}

pub struct AccountLine {
  desk: Desk,
  stands: Memo<Stands>,
  model: Signal<Option<String>>,
  models: Handle,
  options: Handle,
  is_renamed: Signal<bool>,
  names: Choice<String>,
  begins: Choice<With>,
  moves: Errand,
  on_press: OnPress,
  on_choose: Arc<dyn Fn(With) + Send + Sync>,
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
  _close: [Effect; 2],
}

impl Component for AccountLine {
  type Props = AccountLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, id) = (Desk::of(ctx), ctx.props::<AccountLineProps>().account.id.clone());
    let (models, options) = (Handle::new(ctx), Handle::new(ctx));
    Lines::of(ctx).are_led_to(&id, [options.button().clone()]);
    let stands = Stands::watched(ctx, &desk, &id);
    let (is_renamed, moves) = (Signal::new(false), Errand::default());
    let names = {
      let is_renamed = is_renamed.clone();
      Choice::of(&desk, format!("name-of-{id}")).then(move || set(&is_renamed, false))
    };
    let begins = Choice::of(&desk, format!("begins-with-{id}"));
    let model = {
      let (known, begins, id) = (desk.known.clone(), begins.clone(), id.clone());
      let model = ctx.signal(None);
      let named = model.clone();
      // A memo follows only what its first run has read, and which account names the model can change.
      ctx.on_effect(move || {
        let chosen = begins.chosen().and_then(|with: With| with.model);
        set(&named, known.model_name(&id, chosen.as_deref()));
      });
      model
    };
    let on_press = {
      let (desk, begins, moves, id) = (desk.clone(), begins.clone(), moves.clone(), id.clone());
      Arc::new(move |help| {
        begins.forget_the_refusal();
        moves.forget();
        press(&desk, &id, help);
      })
    };
    let on_choose = {
      let (begins, moves) = (begins.clone(), moves.clone());
      Arc::new(move |with| {
        moves.forget();
        choose(&begins, with);
      })
    };
    let save = {
      let names = names.clone();
      Arc::new(move |name| rename(&names, &id, name))
    };
    let cancel = {
      let (names, is_renamed) = (names.clone(), is_renamed.clone());
      Arc::new(move || {
        names.forget_the_refusal();
        set(&is_renamed, false);
      })
    };
    Self {
      stands,
      _close: [&models, &options].map(|menu| closes_without_a_runner(&desk, menu)),
      desk,
      model,
      models,
      options,
      is_renamed,
      names,
      begins,
      moves,
      on_press,
      on_choose,
      save,
      cancel,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AccountLineProps { account, is_first } = ctx.props::<AccountLineProps>().clone();
    let (words, stands) = (Words::of(ctx), self.stands.get());
    let begins = self.begins.or(begins_with(&account));
    // This row is there because another account has found the program since.
    let helps = stands.helps.filter(|help| {
      !(stands.is_asked()
        && matches!(
          help,
          Help::HowToInstall | Help::HowToUpdate | Help::Install | Help::Update
        ))
    });
    let has_model = helps.is_none();
    let models = has_model.then(|| {
      let props = ModelMenuProps {
        handle: self.models.clone(),
        chosen: begins.clone(),
        on_choose: self.on_choose.clone(),
      };
      ctx.mount_keyed::<ModelMenu>("models", props)
    });
    let (is_renamed, name) = (self.is_renamed.get(), self.names.why_refused());
    let says_why = |refusal: Refusal| words.told(&refusal.told).to_string();
    let name = name.map(says_why);
    let refused = self.begins.why_refused().or_else(|| self.moves.refused());
    let refused = refused.map(says_why);
    let row = AccountRow {
      id: key_on(&self.desk, &account.id).into(),
      agent: account.agent.name().to_owned(),
      name: self.names.or(account.name.clone()),
      said: Some(stands.said(&account, &self.desk.clock, &words)),
      helps,
      is_busy: false,
      model: has_model.then(|| (self.model_and_effort(&begins, &words), self.models.clone())),
      options: self.options.clone(),
      renames: is_renamed.then(|| Rename {
        id: key_on(&self.desk, &format!("name-{}", account.id)).into(),
        label: words.t("agents.name_of_the_account"),
        // The field takes this for no change, but it is one while another name is on its way.
        name: match self.names.is_busy() {
          true => "".into(),
          false => account.name.as_str().into(),
        },
        width: 0.0,
        refused: name.as_deref().map(Into::into),
        beside: true,
        save: self.save.clone(),
        cancel: self.cancel.clone(),
      }),
      refused: refused
        .or(name.filter(|_| !is_renamed))
        .or(stands.sign_in_refused.map(says_why)),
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
  fn model_and_effort(&self, begins: &With, words: &Words) -> String {
    let model = self.model.get();
    let model = model.unwrap_or_else(|| words.t("agents.default_model").to_string());
    match begins.effort.as_deref().map(|effort| words.effort(effort)) {
      Some(effort) => words
        .t_args("agents.model_and_effort", [("model", &*model), ("effort", &*effort)])
        .to_string(),
      None => model,
    }
  }

  fn options(&self, account: &Account, is_first: bool, words: &Words) -> Menu {
    let id = &account.id;
    let rename = {
      let (names, is_renamed) = (self.names.clone(), self.is_renamed.clone());
      let (begins, moves) = (self.begins.clone(), self.moves.clone());
      item(&words.t("common.rename"))
        .id(key_on(&self.desk, &format!("rename-{id}")))
        .disabled(self.names.is_busy())
        .on_select(move || {
          names.forget_the_refusal();
          begins.forget_the_refusal();
          moves.forget();
          set(&is_renamed, true);
        })
    };
    let put_first = (!is_first).then(|| {
      let (desk, account) = (self.desk.clone(), id.clone());
      let (begins, moves) = (self.begins.clone(), self.moves.clone());
      item(&words.t("agents.put_first"))
        .id(key_on(&self.desk, &format!("put-first-{id}")))
        .disabled(self.moves.is_busy())
        .on_select(move || {
          let account = account.clone();
          begins.forget_the_refusal();
          moves.ask(&desk, Ask::Change(Change::MoveAccount { account, to: 0 }), drop);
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
    item(label)
      .id(key_on(&self.desk, &id))
      .on_select(move || dialogs.open(dialog.clone()))
  }
}

fn begins_with(account: &Account) -> With {
  With {
    account: account.id.clone(),
    model: account.model.clone(),
    effort: account.effort.clone(),
  }
}

pub fn choose(begins: &Choice<With>, with: With) {
  let With { account, model, effort } = with.clone();
  let change = Change::AccountModel { account, model, effort };
  let kept = with.clone();
  begins.choose(with, change, move |settings| {
    let own = settings.account(&kept.account);
    own.is_none_or(|own| begins_with(own) == kept)
  });
}

fn rename(names: &Choice<String>, account: &str, name: String) {
  let (account, kept) = (account.to_owned(), name.clone());
  let change = Change::RenameAccount {
    account: account.clone(),
    name: name.clone(),
  };
  names.choose(name, change, move |settings| {
    settings.account(&account).is_none_or(|own| own.name == kept)
  });
}
