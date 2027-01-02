use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use simpleharness_link::address::{APP_USER_MODEL_ID, Address};
use simpleharness_link::told;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
  NotificationSetting, ToastFailedEventArgs, ToastNotification, ToastNotificationManager, ToastNotifier,
};
use windows::core::{Error, HSTRING, Ref};

use super::{Notice, Notifier};

const HERE: &str = "chat";

#[derive(Default)]
pub struct WindowsNotices {
  staying: Mutex<HashMap<Address, ToastNotification>>,
}

impl WindowsNotices {
  fn staying(&self) -> MutexGuard<'_, HashMap<Address, ToastNotification>> {
    self.staying.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

fn notifier() -> windows::core::Result<ToastNotifier> {
  ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))
}

impl Notifier for WindowsNotices {
  fn show(&self, notice: &Notice) -> Result<(), String> {
    let says = |error: Error| error.to_string();
    let toast = toast(notice).map_err(says)?;
    let notifier = notifier().map_err(says)?;
    // Before the first notice of a program Windows may have no answer to this, and shows it all the same.
    if let Ok(setting) = notifier.Setting()
      && setting != NotificationSetting::Enabled
    {
      return Err(why_off(setting).into());
    }
    notifier.Show(&toast).map_err(says)?;
    match notice.stays {
      true => self.staying().insert(notice.at.clone(), toast),
      false => self.staying().remove(&notice.at),
    };
    Ok(())
  }

  fn take_away(&self, at: &Address) -> Result<(), String> {
    // Windows promises of the history only that it forgets a notice, not that it leaves the screen as well.
    let staying = self.staying().remove(at);
    if let Some(toast) = staying
      && let Ok(notifier) = notifier()
    {
      // It refuses one that the person has closed.
      let _ = notifier.Hide(&toast);
    }
    let take_away = || {
      let history = ToastNotificationManager::History()?;
      history.RemoveGroupedTagWithId(&tag(at), &group(at), &HSTRING::from(APP_USER_MODEL_ID))
    };
    take_away().map_err(|error| error.to_string())
  }
}

fn toast(notice: &Notice) -> windows::core::Result<ToastNotification> {
  let document = XmlDocument::new()?;
  document.LoadXml(&HSTRING::from(xml(notice)))?;
  let toast = ToastNotification::CreateToastNotification(&document)?;
  toast.SetTag(&tag(&notice.at))?;
  toast.SetGroup(&group(&notice.at))?;
  // `Show` comes back before Windows has looked at it.
  toast.Failed(&TypedEventHandler::new(|_, why: Ref<ToastFailedEventArgs>| {
    let error = Error::from_hresult(why.ok()?.ErrorCode()?);
    tracing::warn!(%error, "Windows does not show a notice");
    Ok(())
  }))?;
  Ok(toast)
}

fn tag(at: &Address) -> HSTRING {
  HSTRING::from(at.chat().to_string())
}

fn group(at: &Address) -> HSTRING {
  HSTRING::from(at.computer().unwrap_or(HERE))
}

fn why_off(setting: NotificationSetting) -> &'static str {
  match setting {
    NotificationSetting::DisabledForApplication => "its notices are switched off for simpleharness",
    NotificationSetting::DisabledForUser => "its notices are switched off for all programs",
    NotificationSetting::DisabledByGroupPolicy => "its notices are switched off by whoever manages this computer",
    _ => "its notices are switched off",
  }
}

fn xml(notice: &Notice) -> String {
  let texts = [Some(&notice.what), Some(&notice.of), notice.words.as_ref()];
  let texts = texts.into_iter().flatten();
  let texts: String = texts.map(|text| format!("<text>{}</text>", escaped(text))).collect();
  let launch = notice.at.to_string();
  let (scenario, actions) = match notice.stays {
    true => (r#" scenario="reminder""#, actions(&launch)),
    false => ("", String::new()),
  };
  format!(
    r#"<toast activationType="protocol" launch="{launch}"{scenario}><visual><binding template="ToastGeneric">{texts}</binding></visual>{actions}</toast>"#
  )
}

/// Windows lets a notice stay only if it has a button, and for that its schema does not count one that opens an address.
/// Hence the second one, which Windows names itself. Without the last line a reminder has a sound of its own.
fn actions(launch: &str) -> String {
  let open = escaped(&told!("notice.open_chat").sentence).replace('"', "&quot;");
  format!(
    r#"<actions><action activationType="protocol" arguments="{launch}" content="{open}"/><action activationType="system" arguments="dismiss" content=""/></actions><audio src="ms-winsoundevent:Notification.Default"/>"#
  )
}

fn escaped(text: &str) -> String {
  let mut escaped = String::new();
  for letter in text.chars() {
    match letter {
      '&' => escaped.push_str("&amp;"),
      '<' => escaped.push_str("&lt;"),
      '>' => escaped.push_str("&gt;"),
      // XML cannot have them, not even escaped.
      '\u{fffe}' | '\u{ffff}' => {}
      _ if letter.is_control() => {}
      _ => escaped.push(letter),
    }
  }
  escaped
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Nothing is shown here: Windows only reads it.
  #[test]
  fn notice_reaches_windows_with_every_letter_and_the_address_of_its_chat() {
    let texts = [
      "\"Claude\" & 'Code' is <b>done</b> &amp; ]]>",
      "Gr\u{fc}\u{df}e \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{b7} caf\u{e9}\\\"x\"",
      "a\u{1}b\u{ffff}c",
    ];
    let mut notice = Notice {
      at: u64::MAX.into(),
      what: texts[0].into(),
      of: texts[1].into(),
      words: Some(texts[2].into()),
      stays: false,
    };
    let read = |notice: &Notice| {
      let document = XmlDocument::new().unwrap();
      document.LoadXml(&HSTRING::from(xml(notice))).unwrap();
      let launch = document
        .DocumentElement()
        .unwrap()
        .GetAttribute(&HSTRING::from("launch"));
      assert_eq!(launch.unwrap(), "simpleharness://chat/18446744073709551615");
      let texts = document.GetElementsByTagName(&HSTRING::from("text")).unwrap();
      let texts = (0..texts.Length().unwrap()).map(|at| texts.Item(at).unwrap().InnerText().unwrap().to_string());
      texts.collect::<Vec<_>>()
    };
    assert_eq!(read(&notice), [texts[0], texts[1], "abc"]);
    notice.words = None;
    assert_eq!(read(&notice), texts[..2]);
  }

  #[test]
  fn notice_that_needs_the_person_stays_and_has_a_button_for_its_chat() {
    let mut notice = Notice {
      at: Address::on("0123abcd", 12).unwrap(),
      what: "Codex needs your yes".into(),
      of: "A chat".into(),
      words: None,
      stays: true,
    };
    let read = |notice: &Notice| {
      let content = toast(notice).unwrap().Content().unwrap();
      let scenario = content
        .DocumentElement()
        .unwrap()
        .GetAttribute(&HSTRING::from("scenario"));
      let actions = content.GetElementsByTagName(&HSTRING::from("action")).unwrap();
      let said = |at: u32, name: &str| {
        let attributes = actions.Item(at).unwrap().Attributes().unwrap();
        let attribute = attributes.GetNamedItem(&HSTRING::from(name)).unwrap();
        attribute.InnerText().unwrap().to_string()
      };
      let actions =
        (0..actions.Length().unwrap()).map(|at| ["activationType", "arguments", "content"].map(|name| said(at, name)));
      (scenario.unwrap().to_string(), actions.collect::<Vec<_>>())
    };
    let (scenario, actions) = read(&notice);
    assert_eq!(scenario, "reminder");
    assert_eq!(
      actions,
      [
        ["protocol", "simpleharness://chat/12/on/0123abcd", "Open chat"],
        ["system", "dismiss", ""]
      ]
    );
    notice.stays = false;
    assert_eq!(read(&notice), (String::new(), Vec::new()));
  }

  #[test]
  fn notice_is_one_that_windows_takes() {
    let notice = Notice {
      at: u64::MAX.into(),
      what: "Codex is done".into(),
      of: "A chat".into(),
      words: None,
      stays: false,
    };
    let toast = toast(&notice).unwrap();
    assert_eq!(toast.Tag().unwrap(), "18446744073709551615");
    assert_eq!(toast.Group().unwrap(), HERE);
  }
}
