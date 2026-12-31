use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::{Account, AgentKind, Change, Settings, base_of_an_api};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{CODE, field, input, main};
use simpleharness_ui::dialog::{NARROW, buttons, dialog};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::grows;
use simpleharness_ui::signals::set;
use url::Url;

use super::address::{self, Fault};
use super::{cancel, on_enter, sees_pictures};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;

#[derive(Clone, PartialEq)]
pub struct EditApiProps {
  pub opened: Opened,
  pub name: String,
}

pub struct EditApi(Arc<Inner>);

struct Inner {
  desk: Desk,
  opened: Opened,
  name: String,
  address: Signal<String>,
  sees: Signal<bool>,
  loses_keys: Memo<usize>,
  place: ElementRef,
  focus: FocusHandle,
  fault: Signal<Option<Fault>>,
  /// It goes on without its dialog: else the keys could be gone and the address still the old one.
  saving: Errand,
}

fn lose_their_keys<'a>(settings: &'a Settings, api: &str, new: &Url) -> impl Iterator<Item = &'a Account> {
  settings.accounts.iter().filter(move |account| match &account.agent {
    AgentKind::Api { name, address, .. } => name == api && address.origin() != new.origin() && account.key.is_some(),
    AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => false,
  })
}

impl Component for EditApi {
  type Props = EditApiProps;

  fn create(ctx: &mut Ctx) -> Self {
    let EditApiProps { opened, name } = ctx.props::<EditApiProps>().clone();
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    let now = settings.with_untracked(|settings| {
      let mut apis = settings.accounts.iter().map(|account| &account.agent);
      let api = apis.find(|agent| agent.name() == name).cloned();
      match api {
        Some(AgentKind::Api { address, images, .. }) => (address::written(&base_of_an_api(address)), images),
        _ => Default::default(),
      }
    });
    let (address, sees) = (Signal::new(now.0), Signal::new(now.1));
    let loses_keys = {
      let (address, name) = (address.clone(), name.clone());
      ctx.memo(move || {
        // Both are read before anything is decided: a memo follows only what its first run has read.
        let (typed, settings) = (address.get(), settings.get());
        address::read(&typed).map_or(0, |new| lose_their_keys(&settings, &name, &new).count())
      })
    };
    Self(Arc::new(Inner {
      desk,
      opened,
      name,
      address,
      sees,
      loses_keys,
      place: ElementRef::new(),
      focus: ctx.focus_handle(),
      fault: Signal::new(None),
      saving: Errand::default(),
    }))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self(inner) = self;
    let words = Words::of(ctx);
    let is_saving = inner.saving.is_busy();
    let label = words.t("accounts.address");
    let typed = {
      let inner = inner.clone();
      input(&label, &inner.address)
        .state(CODE, true)
        .on_input(move |typed| match inner.saving.is_busy() {
          true => typed.prevent_default(),
          false => inner.forgets(),
        })
    };
    let address = field(&label, typed.id("api-address"));
    let refused = inner.saving.refused().map(|refusal| words.told(&refusal.told));
    let wrong: Option<Arc<str>> = inner.fault.get().map(|fault| fault.says(&words)).or(refused);
    let address = match (wrong, inner.loses_keys.get()) {
      (Some(wrong), _) => address.error(&wrong),
      (None, 0) => address,
      (None, many) => address.description(&words.t_count("accounts.another_site", many)),
    };
    let address = Column::new()
      .ref_element(inner.place.clone())
      .child(grows("field", address));
    on_enter(&inner.opened, inner, |inner| inner.saves());
    let save = {
      let saving = inner.clone();
      let saves = inner.desk.keys.presses().once("api-save", move || saving.saves());
      main(&words.t("accounts.save"))
        .id("api-save")
        .loading(is_saving)
        .disabled(!is_saving && inner.desk.known.is_away())
        .on_click(saves)
    };
    let title = words.t_args("accounts.edit_api", [("agent", written_out(&inner.name))]);
    dialog(ctx, &inner.opened, &title)
      .id("edit-api")
      .width(NARROW)
      .child(address)
      .child(sees_pictures(&words, "api-sees", &inner.desk, &inner.sees, is_saving))
      .footer(buttons([
        cancel("api-cancel", &words, &inner.desk, &inner.opened),
        save,
      ]))
  }
}

impl Inner {
  fn forgets(&self) {
    set(&self.fault, None);
    self.saving.forget();
  }

  fn saves(&self) {
    let known = self.desk.known.clone();
    if self.saving.is_busy() || known.is_away() {
      return;
    }
    let address = match address::read(&self.address.get_untracked()) {
      Ok(address) => address,
      Err(fault) => {
        set(&self.fault, Some(fault));
        return self.focus.focus(&self.place);
      }
    };
    set(&self.address, address::written(&address));
    let settings = known.settings().get_untracked();
    let without = lose_their_keys(&settings, &self.name, &address).map(|account| Change::AccountKey {
      account: account.id.clone(),
      key: None,
    });
    let mut changes: Vec<Change> = without.collect();
    changes.push(Change::Api {
      name: self.name.clone(),
      address,
      images: self.sees.get_untracked(),
    });
    let (focus, place) = (self.focus.clone(), self.place.clone());
    let saves = async move {
      for change in changes {
        let changed = known.ask(Ask::Change(change)).await;
        changed.inspect_err(|_| focus.focus(&place))?;
      }
      Ok(())
    };
    let (dialogs, opened) = (self.desk.dialogs.clone(), self.opened.clone());
    self.saving.run(&self.desk, saves, move |()| dialogs.close(&opened));
  }
}
