use std::sync::Arc;

use lurq::app::ctx::{Ctx, Placement};
use lurq::ui::{MenuItem, MenuKeys};
use simpleharness_link::project::Named;

use crate::i18n::Words;
use crate::menu::{Handle, Line, Menu, item, menu, note};
use crate::theme::{Space, Type};
use crate::words::{file_symbol, in_one_line, path_that_fits, split_path};

const WIDTH: f32 = 400.0;
/// What a line has besides its words: the menu, its own edges and the symbol.
const AROUND: f32 = 2.0 * Space::Xs.px() + 2.0 * Space::Sm.px() + 16.0 + Space::Sm.px() + Space::Xs.px();
const LEAST_OF_A_FOLDER: f32 = 120.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names {
  pub letters: Arc<str>,
  pub files: Arc<[Named]>,
  /// For the same letters there can still come others.
  pub is_reading: bool,
}

/// For the field of `keys`, which keeps the focus. It hangs above the element of `handle.button()`.
pub fn file_menu(
  ctx: &mut Ctx,
  id: &str,
  handle: &Handle,
  keys: &MenuKeys,
  names: &Names,
  on_choose: &Arc<dyn Fn(&Named) + Send + Sync>,
) -> Menu {
  let menu = menu(handle)
    .id(id)
    .width(WIDTH)
    .placement(Placement::TopStart)
    .offset(0.0, Space::Sm.px())
    .leaves_focus(keys);
  if names.files.is_empty() {
    return menu.child(note(&Words::of(ctx).t("file_menu.nothing")));
  }
  menu.items(names.files.iter().enumerate().map(|(at, named)| {
    let (on_choose, chosen) = (on_choose.clone(), named.clone());
    line(ctx, named)
      .id(format!("{id}-{at}"))
      // With other letters the best match is the one that Enter takes again.
      .key(format!("{}\n{}", names.letters, named.path))
      .on_select(move || on_choose(&chosen))
  }))
}

fn line(ctx: &Ctx, Named { path, is_folder }: &Named) -> MenuItem {
  let (name, folder) = split_path(path);
  let (name, folder) = (in_one_line(name), in_one_line(folder));
  let line = item(&name).icon(if *is_folder { "folder" } else { file_symbol(path) });
  if folder.is_empty() {
    return line;
  }
  let app = ctx.app_ref();
  let wide = |text: &str| app.measure_text(text, &Type::Label.style()).width;
  let room = (WIDTH - AROUND - wide(&name)).max(LEAST_OF_A_FOLDER);
  let below = |folder: &str| format!("· {folder}");
  line.beside(&below(&path_that_fits(&folder, |short| wide(&below(short)) <= room)))
}
