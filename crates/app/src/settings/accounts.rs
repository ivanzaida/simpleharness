mod adding;
mod address;
mod attempt;
mod edit;
mod key;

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

fn cancel(words: &Words, desk: &Desk, opened: &Opened) -> Button {
  let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
  quiet(&words.t("common.cancel")).on_click(move |_| dialogs.close(&opened))
}

fn sees_pictures(words: &Words, id: &str, sees: &Signal<bool>, is_locked: bool) -> Row {
  let label = words.t("accounts.sees_pictures");
  let switch = switch(&label).id(id);
  Row::new()
    .min_height(height::ROW)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(Text::new(&label).variant(Type::Label.wrapped()).flex(1.0))
    .child(match is_locked {
      true => switch.on(sees.get()),
      false => switch.bind(sees.clone()),
    })
}
