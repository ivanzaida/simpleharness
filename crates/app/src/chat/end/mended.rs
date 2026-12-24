use simpleharness_ui::signals::set;

use crate::known::{Known, Mend, OpenChat, Said, SignInTo};
use crate::story::Key;

#[derive(Clone, PartialEq)]
struct Since {
  key: Option<String>,
  times_signed_in: u64,
  was_refused: bool,
}

/// That an account stands well proves nothing by itself: many an API lists its models whatever the key, and a program can
/// count as signed in that is refused. So something has to have happened since this end was seen first.
pub fn is_mended(known: &Known, chat: &OpenChat, line: Key, account: &str, mend: Mend) -> bool {
  let stands_well = matches!(known.standing(account).get(), Said::Is(_));
  if mend == Mend::Install {
    return stands_well;
  }
  let key = known.settings().with(|settings| settings.account(account)?.key.clone());
  let times_signed_in = known.times_signed_in(&SignInTo::Account(account.to_owned())).get();
  let is_refused = known.mends(account).is_some();

  let kept = chat.own::<Option<Since>>(line);
  let mut since = kept.get_untracked().unwrap_or_else(|| Since {
    key: key.clone(),
    times_signed_in,
    was_refused: false,
  });
  since.was_refused |= is_refused;
  set(&kept, Some(since.clone()));

  let has_another_key = key.is_some() && key != since.key;
  let has_signed_in = times_signed_in != since.times_signed_in;
  !is_refused && (has_another_key || has_signed_in || (since.was_refused && stands_well))
}
