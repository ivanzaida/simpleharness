use jiff::Timestamp;
use jiff::tz::TimeZone;
use simpleharness_link::helper::{Free, Left, OfHelper, Role};
use simpleharness_link::mail::{Mail, Party};
use simpleharness_link::told::Told;
use simpleharness_link::worktree::Names;

use super::models::choice;
use crate::event::{Ended, Failure, FailureKind};
pub(crate) use crate::tools::commands::long;
use crate::tools::delegate::NAME;
use crate::tools::send_message::NAME as WRITE;

pub const MOST_OF_BEGINNING: usize = 24 * 1024;
pub const MOST_OF_END: usize = 8 * 1024;
pub const MOST_COMMITS: usize = 10;
const MOST_FILES: usize = 20;
const MOST_RETOLD: usize = 3;

pub const ASK_THE_USER: &str = prompt!("helpers/ask-the-user");
pub const ONLY_THE_USER: &str = prompt!("helpers/only-the-user");

pub const ALONE: &str = prompt!("helpers/alone");

pub fn asked(question: &Mail) -> String {
  let (number, name) = match &question.from {
    Party::Helper { helper, name } => (*helper, name.as_str()),
    _ => Default::default(),
  };
  prompt!("helpers/asked", number, name, write = WRITE, question = question.text)
}

pub fn let_go(number: u32, name: &str) -> String {
  prompt!("helpers/let-go", number, name)
}

pub fn answered(text: &str) -> String {
  prompt!("helpers/answered", text)
}

pub(super) fn reason(told: &Told) -> &str {
  let sensitive = super::models::private(&told.sentence);
  match told.key.as_str() {
    "agent.signed_out" if sensitive => "The account is signed out. Ask the user to sign in.",
    "agent.key_refused" => "The provider refused the account key.",
    "settings.key_gone" => "The account key is missing or damaged.",
    "settings.key_not_read" => "The account key could not be read.",
    "agent.at_limit" => "The account is at its limit.",
    "agent.model_at_limit" => "The model is at its limit on this account.",
    "agent.out_of_money" => "The account has no money left.",
    "agent.session_lost" => "The agent no longer has this conversation.",
    "agent.models_unsaid" => "The account did not list its models.",
    "program.not_installed" => "The agent is not installed or is missing from PATH.",
    "program.not_started" => "The agent could not be started.",
    "codex.too_old" | "claude_code.too_old_for_usage" => "The installed agent is too old. Ask the user to update it.",
    "account.gone" | "account.gone_take_another" | "helper.no_account" => "The account is no longer available.",
    "helper.unknown_account" => "There is no account with that name.",
    "helper.no_model" | "claude_code.no_model" | "codex.no_model" | "codex.no_such_model" => {
      "The requested model is unavailable on this account."
    }
    "helper.no_models" => "The account has no models available.",
    "helper.no_efforts" | "helper.no_effort" if sensitive => "The requested effort is unavailable for this model.",
    "codex.no_such_effort" => "The requested effort is unavailable for this model.",
    "codex.no_efforts" => "The model offers no choice of effort.",
    "chat_api.no_default_model" => "The API has no default model. Choose one.",
    "chat_api.strange_key" => "The account key contains invalid characters.",
    "chat_api.too_long" | "chat_api.no_room" => "The conversation is too long for this model.",
    "chat_api.no_capacity" => "The API did not have enough capacity to finish.",
    "chat_api.held_back" => "The API held back the answer.",
    "chat_api.too_many_requests" => "The helper reached the request limit for this message.",
    "chat_api.not_saved" => "The conversation could not be saved.",
    "chat_api.cut_off" => "The API cut the answer short.",
    "chat_api.lost" => "The connection to the chat API was lost.",
    "chat_api.not_reached" | "chat_api.no_connections" => {
      "The chat API could not be reached. Check the account in settings."
    }
    "chat_api.no_stream" | "chat_api.no_stream_because" | "chat_api.not_understood" => {
      "The chat API returned an unexpected response."
    }
    "chat_api.refused" | "chat_api.refused_because" => "The chat API refused the request.",
    "chat_api.overloaded" | "chat_api.overloaded_because" => {
      "The chat API has a fault or is overloaded. Try again later."
    }
    "chat_api.broke_off" | "chat_api.broke_off_because" | "chat_api.unknown_end" => {
      "The chat API stopped before finishing its answer."
    }
    _ if sensitive => "The helper failed. Ask the user to check the local diagnostic.",
    _ => &told.sentence,
  }
}

/// For the agent of another chat, which is told no address of an account.
pub(crate) fn why_not(told: Told) -> String {
  let told = told.whole();
  match super::models::private(&told.sentence) {
    true => reason(&told).into(),
    false => told.sentence,
  }
}

pub(super) fn reset_time(until: Option<u64>) -> String {
  until
    .and_then(local_time)
    .map_or(String::new(), |at| format!(" It can be used again at {at}."))
}

pub(super) fn free(free: &Free) -> String {
  let names = super::listed(&free.accounts);
  match (free.accounts.is_empty(), free.is_cut_short) {
    (true, false) => " None of its other accounts is free.".into(),
    (true, true) => " None of its other accounts is known to be free, for the look at them was interrupted.".into(),
    (false, false) => format!(" Free: {names}."),
    (false, true) => format!(" Free: {names}. There may be more, for the look at them was interrupted."),
  }
}

pub(super) fn instead(of_limit: Option<&Free>, names: &[String]) -> String {
  of_limit.map_or_else(|| accounts(names), free)
}

pub(super) fn accounts(names: &[String]) -> String {
  if names.is_empty() {
    return String::new();
  }
  format!(" Accounts in order: {}.", super::listed(names))
}

pub fn told(of: &OfHelper) -> String {
  let mut said = format!("{}.", capital(&became(of)));
  let mut add = |sentence: &str| said += &format!(" {sentence}");
  match &of.ended {
    Ended::Stopped if of.stopped_by.is_none() => add(ASK_THE_USER),
    Ended::Failed(failure)
      if matches!(
        failure.kind,
        FailureKind::NotInstalled | FailureKind::SignedOut | FailureKind::KeyRefused
      ) =>
    {
      add(ONLY_THE_USER)
    }
    Ended::Done | Ended::Interrupted | Ended::Stopped | Ended::Failed(_) => {}
  }
  if let Some(left) = &of.left {
    add(&left_in(left));
  }
  if of.left.is_none() && (of.ended != Ended::Done || of.said.trim().is_empty()) {
    match of.changed.count {
      0 => add("It changed no files."),
      _ => add(&format!("It changed {}.", listed(&of.changed, MOST_FILES))),
    }
    if of.may_have_changed_more {
      add("It also used commands or servers, or was cut off in the middle of a change, so there may be more; look.");
    }
  }
  add(&format!("To go on with it, call `{NAME}` with `helper` {}.", of.helper));
  if of.said.trim().is_empty() {
    add("It has said nothing at its end.");
  }
  said
}

/// An agent whose turn was stopped before it had heard of this reads nothing else about it.
pub fn retold(of: &OfHelper) -> String {
  let became = became(of);
  match &of.left {
    Some(left) => {
      let left = left_with(left, MOST_RETOLD, MOST_RETOLD);
      format!("{became}. {}", left.trim_end_matches('.'))
    }
    None => became,
  }
}

pub(super) fn who(by: &simpleharness_link::chat::Begun, alias: Option<&str>, account: Option<&str>) -> String {
  let mut name = format!("`{}`", super::models::agent_name(&by.agent, alias));
  if let Some(account) = account {
    name += &format!(", account `{account}`");
  }
  if let Some(model) = &by.model {
    name += &format!(", {}", choice("model", model));
  }
  if let Some(effort) = &by.effort {
    name += &format!(", {}", choice("effort", effort));
  }
  name
}

fn became(of: &OfHelper) -> String {
  let who = format!(
    "helper {}, `{}` ({}),",
    of.helper,
    of.name,
    who(&of.by, of.agent_alias.as_deref(), of.account_name.as_deref())
  );
  let time = long(of.worked.unwrap_or_else(|| of.at.saturating_sub(of.begun)));
  match &of.ended {
    Ended::Done => format!("{who} is done after {time}"),
    Ended::Stopped if of.stopped_by.is_some() => {
      format!("{who} was stopped after {time}, for nobody waited for it any more")
    }
    Ended::Stopped => format!("{who} was stopped by the user after {time}"),
    Ended::Interrupted => format!("{who} was cut off after {time}, for the app has ended"),
    Ended::Failed(failure) => {
      let mut failed = format!("{who} has failed after {time}: {}", reason(&failure.told));
      if let FailureKind::AtLimit { until } = failure.kind {
        failed += &reset_time(until);
      }
      failed += &instead(of.free.as_ref(), &of.accounts);
      failed.trim_end_matches('.').to_owned()
    }
  }
}

pub fn how(ended: &Ended) -> String {
  match ended {
    Ended::Done => "is done".into(),
    Ended::Stopped => "was stopped".into(),
    Ended::Interrupted => "was cut off as the app ended".into(),
    Ended::Failed(failure) => {
      let why = reason(&failure.told).trim_end_matches('.');
      let what_now = what_now(failure).map(|what_now| format!(". {}", what_now.trim_end_matches('.')));
      format!("has failed: {why}{}", what_now.unwrap_or_default())
    }
  }
}

fn what_now(failure: &Failure) -> Option<String> {
  match failure.kind {
    FailureKind::NotInstalled | FailureKind::SignedOut | FailureKind::KeyRefused => Some(ONLY_THE_USER.into()),
    FailureKind::AtLimit { until } => {
      let time = until.and_then(local_time)?;
      Some(format!("It can be used again at {time}."))
    }
    FailureKind::SessionLost | FailureKind::Picture(_) | FailureKind::Other => None,
  }
}

pub fn of_role(role: &Role) -> String {
  let mut said = String::new();
  if !role.not_followed.is_empty() {
    let not_followed = super::listed(&role.not_followed);
    said += &format!(" In the file of its role this does not count here: {not_followed}.");
  }
  if !role.not_here.is_empty() {
    let not_here = super::listed(&role.not_here);
    said +=
      &format!(" Nobody has a tool now that these lines of it name, and they count once somebody has: {not_here}.");
  }
  said
}

pub fn left_in(left: &Left) -> String {
  left_with(left, MOST_COMMITS, MOST_FILES)
}

fn left_with(left: &Left, most_commits: usize, most_files: usize) -> String {
  let on = match &left.branch {
    Some(branch) => format!("on the branch `{branch}`"),
    None => "on no branch".into(),
  };
  if left.is_unknown {
    return format!(
      "Its worktree is `{}`, {on}. Git did not say what is in it, so look there before you go on.",
      left.folder
    );
  }
  let count = left.commits.count;
  let nowhere_else = match left.unmerged {
    0 => " and merged already".into(),
    unmerged if unmerged >= count => String::new(),
    unmerged => format!(", {unmerged} of them nowhere else"),
  };
  let commits = match count {
    0 => "no commits".into(),
    _ => format!(
      "{}{nowhere_else} ({})",
      so_many(count, "commit"),
      listed(&left.commits, most_commits)
    ),
  };
  let uncommitted = match left.uncommitted.count {
    0 => "Nothing in it is left uncommitted.".into(),
    1 => format!(
      "1 file in it is not committed: {}.",
      listed(&left.uncommitted, most_files)
    ),
    count => format!(
      "{count} files in it are not committed: {}.",
      listed(&left.uncommitted, most_files)
    ),
  };
  format!("Its worktree is `{}`, {on}, with {commits}. {uncommitted}", left.folder)
}

fn so_many(count: u64, what: &str) -> String {
  match count {
    1 => format!("1 {what}"),
    _ => format!("{count} {what}s"),
  }
}

fn listed(names: &Names, most: usize) -> String {
  let mut shown: Vec<_> = names.first.iter().take(most).map(|name| format!("`{name}`")).collect();
  let more = names.count.saturating_sub(shown.len() as u64);
  if more > 0 {
    shown.push(format!("and {more} more"));
  }
  shown.join(", ")
}

fn capital(text: &str) -> String {
  let (first, rest) = text.split_at(text.len().min(1));
  first.to_uppercase() + rest
}

pub fn local_time(milliseconds: u64) -> Option<String> {
  let time = Timestamp::from_millisecond(milliseconds.try_into().ok()?).ok()?;
  let time = time.to_zoned_datetime(TimeZone::system());
  Some(time.strftime("%H:%M on %Y-%m-%d").to_string())
}

/// `None` if it need not be cut. Together the two are below the about 40,000 characters at which Codex cuts by itself.
pub fn cut(text: &str, beginning: usize, end: usize) -> Option<String> {
  if text.len() <= beginning + end {
    return None;
  }
  let beginning = text.floor_char_boundary(beginning);
  let end = text.ceil_char_boundary(text.len() - end);
  Some(format!(
    "{}\n\n[{} KB in the middle are left out here. Ask the helper for what you miss.]\n\n{}",
    &text[..beginning],
    (end - beginning).div_ceil(1024),
    &text[end..]
  ))
}

#[cfg(test)]
mod tests {
  use simpleharness_link::chat::Begun;

  use super::*;

  fn names(count: u64, first: &[&str]) -> Names {
    Names {
      count,
      first: first.iter().map(|&name| name.into()).collect(),
    }
  }

  fn of(ended: Ended) -> OfHelper {
    OfHelper {
      account_name: None,
      agent_alias: None,
      accounts: Vec::new(),
      free: None,
      helper: 3,
      name: "winter".into(),
      by: Begun {
        agent: "Codex".into(),
        account: "work".into(),
        model: None,
        effort: None,
      },
      call: "a".into(),
      begun: 1000,
      at: 253_000,
      worked: None,
      ended,
      stopped_by: None,
      left: None,
      changed: Names::default(),
      may_have_changed_more: false,
      said: "It reads them.".into(),
    }
  }

  fn left() -> Left {
    Left {
      worktree: 5,
      folder: r"E:\app\.simpleharness\worktrees\winter".into(),
      branch: Some("winter".into()),
      is_unknown: false,
      commits: names(2, &["0a1b2c3 Skip the line", "4d5e6f7 Read times"]),
      unmerged: 2,
      lines: None,
      uncommitted: names(3, &["src/time.rs", "notes.md"]),
    }
  }

  #[test]
  fn helper_keeps_provider_diagnostics_local_even_when_the_failure_is_retold() {
    let diagnostic = simpleharness_link::told!(
      "chat_api.refused_because",
      name = "Local",
      status = "400",
      why = "private detail"
    );
    let refused = super::super::NotGiven::from(diagnostic.clone());
    assert!(refused.to_person.sentence.contains("private detail"));
    let failed = of(Ended::Failed(Failure {
      kind: FailureKind::Other,
      told: diagnostic,
    }));
    for reply in [refused.to_agent, told(&failed), retold(&failed), how(&failed.ended)] {
      assert!(
        reply.contains("refused") && !reply.contains("private detail"),
        "{reply}"
      );
    }
  }

  #[test]
  fn helper_words_for_another_agent_have_no_address_in_them() {
    let refused = |agent: &str| simpleharness_link::told!("agent.key_refused", agent);
    assert_eq!(
      why_not(refused("https://example.org")),
      "The provider refused the account key."
    );
    assert!(why_not(refused("DeepSeek")).contains("DeepSeek"));
  }

  #[test]
  fn helper_replays_the_saved_alias_and_alternatives_even_after_a_collision() {
    let mut failed = of(Ended::Failed(Failure {
      kind: FailureKind::KeyRefused,
      told: simpleharness_link::told!("agent.key_refused", agent = "https://example.org"),
    }));
    failed.by.agent = "https://example.org".into();
    failed.agent_alias = Some("API 1-2".into());
    failed.account_name = Some("Review".into());
    failed.accounts = vec!["Review".into(), "Backup".into()];
    for reply in [told(&failed), retold(&failed)] {
      assert!(
        reply.contains("`API 1-2`, account `Review`") && reply.contains("`Backup`"),
        "{reply}"
      );
      assert!(
        reply.contains("refused the account key") && !reply.contains("example.org"),
        "{reply}"
      );
    }
  }

  #[test]
  fn helper_at_its_limit_names_what_is_known_to_be_free() {
    let all = || vec!["Main".to_owned(), "Work".to_owned()];
    let free = |accounts: &[&str], is_cut_short| {
      let accounts = accounts.iter().map(|&name| name.into()).collect();
      Some(Free { accounts, is_cut_short })
    };
    for (free, accounts, said) in [
      (free(&["Work"], false), vec![], "Free: `Work`. To go on"),
      (free(&[], false), vec![], "None of its other accounts is free. To go on"),
      (
        free(&["Work"], true),
        vec![],
        "Free: `Work`. There may be more, for the look at them was interrupted.",
      ),
      (
        free(&[], true),
        vec![],
        "None of its other accounts is known to be free, for the look at them was interrupted.",
      ),
      // As older chats have it.
      (None, all(), "Accounts in order: `Main`, `Work`."),
      (None, vec![], "To go on"),
    ] {
      let limit = OfHelper {
        free,
        accounts,
        ..of(Ended::Failed(Failure {
          kind: FailureKind::AtLimit { until: None },
          told: simpleharness_link::told!("agent.at_limit", agent = "Codex"),
        }))
      };
      let told = told(&limit).replace("It changed no files. ", "");
      let after = told.split_once("The account is at its limit. ").unwrap().1;
      assert!(after.starts_with(said), "{told}");
    }
  }

  #[test]
  fn helper_that_is_done_is_told_of_in_a_few_words() {
    let done = of(Ended::Done);
    let worked = OfHelper {
      worked: Some(29_000),
      ..done.clone()
    };
    assert!(
      told(&worked).starts_with("Helper 3, `winter` (`Codex`), is done after 29.0 s."),
      "{}",
      told(&worked)
    );
    let intro = "Helper 3, `winter` (`Codex`), is done after 4 min 12 s.";
    let go_on = "To go on with it, call `delegate` with `helper` 3.";
    assert_eq!(told(&done), format!("{intro} {go_on}"));
    let in_worktree = OfHelper {
      left: Some(left().into()),
      ..done.clone()
    };
    let expected = format!(
      r"{intro} Its worktree is `E:\app\.simpleharness\worktrees\winter`, on the branch `winter`, with 2 commits (`0a1b2c3 Skip the line`, `4d5e6f7 Read times`). 3 files in it are not committed: `src/time.rs`, `notes.md`, and 1 more. {go_on}"
    );
    assert_eq!(told(&in_worktree), expected);
    let silent = OfHelper {
      said: " \n".into(),
      changed: names(1, &["a.rs"]),
      may_have_changed_more: true,
      ..done
    };
    let said = told(&silent);
    assert!(said.contains(" It changed `a.rs`. It also used commands"), "{said}");
    assert!(said.ends_with("It has said nothing at its end."), "{said}");
  }

  #[test]
  fn helper_that_was_cut_off_is_told_of_with_what_can_be_done() {
    let failed = |kind| {
      let told = Told::said("Codex is at its limit.");
      told_of(of(Ended::Failed(Failure { kind, told })))
    };
    fn told_of(of: OfHelper) -> String {
      told(&of)
    }
    let limit = failed(FailureKind::AtLimit {
      until: Some(1_800_000_000_000),
    });
    assert!(
      limit.contains(" has failed after 4 min 12 s: Codex is at its limit. It can be used again at "),
      "{limit}"
    );
    assert!(failed(FailureKind::SignedOut).contains(ONLY_THE_USER));
    let stopped = told_of(of(Ended::Stopped));
    assert!(
      stopped.contains("was stopped by the user after 4 min 12 s. Do not give the task away again"),
      "{stopped}"
    );
    assert!(stopped.contains(" It changed no files. To go on"), "{stopped}");
    let cut_off = told_of(of(Ended::Interrupted));
    assert!(
      cut_off.contains("was cut off after 4 min 12 s, for the app has ended."),
      "{cut_off}"
    );
  }

  #[test]
  fn helper_is_told_of_again_with_where_its_work_is() {
    let done = of(Ended::Done);
    assert_eq!(retold(&done), "helper 3, `winter` (`Codex`), is done after 4 min 12 s");
    let in_worktree = OfHelper {
      left: Some(Box::new(Left {
        commits: names(12, &["a", "b", "c", "d", "e"]),
        unmerged: 12,
        uncommitted: Names::default(),
        ..left()
      })),
      ..done
    };
    let expected = r"helper 3, `winter` (`Codex`), is done after 4 min 12 s. Its worktree is `E:\app\.simpleharness\worktrees\winter`, on the branch `winter`, with 12 commits (`a`, `b`, `c`, and 9 more). Nothing in it is left uncommitted";
    assert_eq!(retold(&in_worktree), expected);
  }

  #[test]
  fn helper_says_what_became_of_its_commits() {
    let with = |commits: Names, unmerged, uncommitted: Names| {
      left_in(&Left {
        commits,
        unmerged,
        uncommitted,
        ..left()
      })
    };
    let one = || names(1, &["0a1b2c3 One"]);
    for (said, part) in [
      (
        with(Names::default(), 0, Names::default()),
        "with no commits. Nothing in it is left",
      ),
      (
        with(one(), 1, Names::default()),
        "with 1 commit (`0a1b2c3 One`). Nothing",
      ),
      (
        with(one(), 0, one()),
        "with 1 commit and merged already (`0a1b2c3 One`). 1 file in it is not",
      ),
      (
        with(names(3, &["a"]), 1, one()),
        "with 3 commits, 1 of them nowhere else (`a`, and 2 more).",
      ),
    ] {
      assert!(said.contains(part), "{said}");
    }
    let nowhere = left_in(&Left { branch: None, ..left() });
    assert!(nowhere.contains(", on no branch, with"), "{nowhere}");
    let unknown = left_in(&Left {
      is_unknown: true,
      ..left()
    });
    assert!(
      unknown.contains(", on the branch `winter`. Git did not say"),
      "{unknown}"
    );
  }
}
