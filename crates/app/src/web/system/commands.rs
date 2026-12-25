use lurq_browser::{MenuItem, MenuKind};
use simpleharness_ui::i18n::Words;

/// Only what has a meaning in a pane, in our words. The browser's own menu also opens windows, asks other services and prints.
pub fn ours(words: &Words, items: Vec<MenuItem>) -> Vec<MenuItem> {
  let mut ours: Vec<MenuItem> = Vec::new();
  for item in items {
    if item.kind == MenuKind::Separator {
      let is_behind_another = ours.last().is_none_or(|last| last.kind == MenuKind::Separator);
      if !is_behind_another {
        ours.push(item);
      }
      continue;
    }
    let label = match &*item.name {
      "back" => words.t("browser.commands.back"),
      "forward" => words.t("browser.commands.forward"),
      "reload" => words.t("browser.commands.reload"),
      "undo" => words.t("browser.commands.undo"),
      "redo" => words.t("browser.commands.redo"),
      "cut" => words.t("browser.commands.cut"),
      "copy" => words.t("browser.commands.copy"),
      "paste" => words.t("browser.commands.paste"),
      "pasteAndMatchStyle" => words.t("browser.commands.paste_plain"),
      "selectAll" => words.t("browser.commands.select_all"),
      "openLinkInNewWindow" => words.t("browser.commands.open_link"),
      "copyLinkLocation" => words.t("browser.commands.copy_link"),
      "saveImageAs" => words.t("browser.commands.save_picture"),
      "copyImage" => words.t("browser.commands.copy_picture"),
      "copyImageLocation" => words.t("browser.commands.copy_picture_address"),
      _ => continue,
    };
    ours.push(MenuItem {
      label: label.to_string(),
      ..item
    });
  }
  while ours.last().is_some_and(|last| last.kind == MenuKind::Separator) {
    ours.pop();
  }
  ours
}
