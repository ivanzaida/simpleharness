use lurq_browser::{MenuItem, MenuKind, Reply};
use simpleharness_ui::i18n::Words;

const RELOAD: &str = "reload";

/// The browser's own menu also opens windows, asks other services and prints.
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
      RELOAD => words.t("browser.commands.reload"),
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

/// The browser's own does nothing on a page that a form has led to: it waits for somebody to be asked, and WebView2 asks nobody.
pub fn with_our_reload(
  items: &[MenuItem],
  reply: Reply<i32>,
  loads_again: impl FnOnce() + Send + 'static,
) -> Reply<i32> {
  let reload = items.iter().find(|item| item.name == RELOAD).map(|item| item.id);
  Reply::new(move |chosen: Option<i32>| match chosen {
    Some(chosen) if reload == Some(chosen) => {
      reply.refuse();
      loads_again();
    }
    Some(chosen) => reply.give(chosen),
    None => reply.refuse(),
  })
}

pub fn that_write(items: &[MenuItem]) -> Vec<i32> {
  let writes = |item: &&MenuItem| matches!(&*item.name, "cut" | "paste" | "pasteAndMatchStyle");
  items.iter().filter(writes).map(|item| item.id).collect()
}
