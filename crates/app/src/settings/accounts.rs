mod adding;
mod address;
mod attempt;
mod edit;
mod key;

use std::sync::Arc;

use lurq::components::{Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::ui::Button;
use simpleharness_ui::controls::{quiet, switch};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::{Space, Type, height};

pub use self::adding::{AddAccount, AddAccountProps, AddApi, AddApiProps};
pub use self::edit::{EditApi, EditApiProps};
pub use self::key::{KeyOf, KeyOfProps};
use crate::desk::Desk;
use crate::place::Opened;

/// The dialogs hold what Enter does, and an attempt holds the dialogs, so with an `Arc` in it it would never end.
pub(super) fn on_enter<T: Send + Sync + 'static>(
  opened: &Opened,
  own: &Arc<T>,
  does: impl Fn(&Arc<T>) + Send + Sync + 'static,
) {
  let own = Arc::downgrade(own);
  opened.on_enter(move || {
    if let Some(own) = own.upgrade() {
      does(&own);
    }
  });
}

pub(super) fn cancel(id: &str, words: &Words, desk: &Desk, opened: &Opened) -> Button {
  let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
  let closes = desk.keys.presses().once(id, move || dialogs.close(&opened));
  quiet(&words.t("common.cancel")).id(id).on_click(closes)
}

fn sees_pictures(words: &Words, id: &'static str, desk: &Desk, sees: &Signal<bool>, is_locked: bool) -> Row {
  let label = words.t("accounts.sees_pictures");
  let (control, turned) = (desk.keys.presses().control(id), sees.clone());
  let turns = move |sees| {
    if !is_locked && control.hears() {
      turned.set(sees);
    }
  };
  let switch = switch(&label).id(id).on(sees.get()).on_change(turns);
  Row::new()
    .min_height(height::ROW)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(Text::new(&label).variant(Type::Label.wrapped()).flex(1.0))
    .child(switch)
}
