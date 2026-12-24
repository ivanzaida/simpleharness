use serde_json::{Value, json};
use simpleharness_link::agent::{Credits, Quota, UsedLimit};
use tokio::time::timeout;

use super::account::Login;
use super::{Codex, SIGNED_OUT, app_server, is_new_enough, says_signed_out};
use crate::agent::AgentError;
use crate::agent::usage::{amount, in_order, milliseconds, no_answer, not_known, percent};
use crate::halves;
use crate::process::Launch;

const NAME: &str = "Codex";
/// The limits that hold for every model without one of its own.
const OF_ALL: &str = "codex";

impl Codex {
  pub(super) async fn asked_for_usage(&self) -> Result<Option<Quota>, AgentError> {
    if self.endpoint.is_some() {
      return Ok(None);
    }
    let program = self.program()?;
    // One after the other: only so many programs may run for this at a time.
    is_new_enough(self.ask(&program, ["--version"]).await?)?;
    match self.login(&program).await? {
      Login::Out => Err(SIGNED_OUT),
      Login::Key(_) => Ok(None),
      Login::ChatGpt | Login::Other => {
        let quota = timeout(self.usage_wait, ask(self.app_server(&program))).await;
        quota.map_err(|_| no_answer(NAME))?.map(Some)
      }
    }
  }
}

/// The answer names the account. So nothing of it is quoted, whether it can be read or not.
async fn ask(launch: Launch) -> Result<Quota, AgentError> {
  // Without this it also lists each reset that the account could take. None is ever taken here: that would spend it.
  let params = json!({"excludeResetCreditDetails": true});
  let mut running = app_server::ask(launch, "account/rateLimits/read", params)?;
  while let Some(line) = running.next_line().await? {
    let message = halves::read::<Value>(&line).unwrap_or_default();
    if message["id"] != app_server::ASKED || !message["method"].is_null() {
      continue;
    }
    if message["error"]["message"].as_str().is_some_and(says_signed_out) {
      return Err(SIGNED_OUT);
    }
    let quota = quota(&message["result"]);
    return match quota == Quota::default() {
      true => Err(not_known(NAME)),
      false => Ok(quota),
    };
  }
  Err(not_known(NAME))
}

fn quota(answer: &Value) -> Quota {
  let each = answer["rateLimitsByLimitId"].as_object();
  let each = each.into_iter().flatten().map(|(id, said)| (Some(id.as_str()), said));
  let quota = read(each.collect());
  match quota == Quota::default() {
    true => read(vec![(None, &answer["rateLimits"])]),
    false => quota,
  }
}

fn read(mut each: Vec<(Option<&str>, &Value)>) -> Quota {
  // Credits can stand with every limit, and are the same ones.
  each.sort_by_key(|(id, _)| *id != Some(OF_ALL));
  Quota {
    limits: in_order(each.iter().flat_map(|(id, said)| limits(*id, said))),
    credits: each.iter().find_map(|(_, said)| credits(said)),
    ..Quota::default()
  }
}

fn limits(id: Option<&str>, said: &Value) -> Vec<UsedLimit> {
  let id = id.or(said["limitId"].as_str()).filter(|id| *id != OF_ALL);
  let names = [&said["limitName"], &said["normalModelSlug"]];
  let model = id.map(|id| names.into_iter().find_map(Value::as_str).unwrap_or(id));
  // Which of the two is the longer one is not the same on every plan.
  let windows = [&said["primary"], &said["secondary"]].into_iter();
  let limits = windows.filter_map(|window| {
    Some(UsedLimit {
      minutes: window["windowDurationMins"].as_u64().filter(|minutes| *minutes > 0),
      model: model.map(Into::into),
      percent: percent(&window["usedPercent"], 100)?,
      resets: milliseconds(&window["resetsAt"]),
    })
  });
  limits.collect()
}

fn credits(said: &Value) -> Option<Credits> {
  let said = &said["credits"];
  if said["unlimited"] == true {
    return Some(Credits::Unlimited);
  }
  // An account that has never had any says so, with a balance of 0.
  if said["hasCredits"] == false {
    return None;
  }
  amount(&said["balance"]).map(Credits::Left)
}

#[cfg(test)]
mod tests {
  use simpleharness_link::agent::Amount;

  use super::*;

  const WEEK: u64 = 7 * 24 * 60;
  const RESETS: u64 = 1_798_378_200_000;

  fn window(percent: u64, minutes: u64) -> Value {
    json!({"usedPercent": percent, "windowDurationMins": minutes, "resetsAt": RESETS / 1000})
  }

  fn of_all() -> Value {
    json!({
      "limitId": "codex", "limitName": null, "normalModelSlug": null, "primary": window(61, WEEK), "secondary": null,
      "credits": {"hasCredits": true, "unlimited": false, "balance": "587.0412350000"},
      "individualLimit": null, "spendControlReached": false, "planType": "plus", "rateLimitReachedType": null,
    })
  }

  fn answer(limits: &[(&str, Value)]) -> Value {
    let by_id: serde_json::Map<_, _> = limits
      .iter()
      .map(|(id, said)| ((*id).to_owned(), said.clone()))
      .collect();
    json!({
      "rateLimits": of_all(), "rateLimitsByLimitId": by_id, "accountId": "made-up",
      "rateLimitResetCredits": {"availableCount": 1, "credits": null},
    })
  }

  fn used(minutes: Option<u64>, model: Option<&str>, percent: u8) -> UsedLimit {
    UsedLimit {
      minutes,
      model: model.map(Into::into),
      percent,
      resets: Some(RESETS),
    }
  }

  #[test]
  fn codex_usage_is_read_from_its_limits() {
    let quota = quota(&answer(&[("codex", of_all())]));
    assert_eq!(quota.limits, [used(Some(WEEK), None, 61)]);
    assert_eq!(quota.credits, Some(Credits::Left(Amount(587_041_235))));
    assert_eq!((quota.extra, quota.money), (None, Vec::new()));
  }

  #[test]
  fn codex_usage_knows_a_window_by_its_length_and_a_limit_by_its_model() {
    let mut both = of_all();
    both["secondary"] = window(7, 300);
    let named = json!({"limitName": "GPT-Other", "primary": window(100, WEEK), "secondary": window(3, 300)});
    let by_slug = json!({"limitName": null, "normalModelSlug": "gpt-more", "primary": window(1, 300)});
    let unnamed = json!({"primary": window(2, 300), "credits": {"unlimited": true}});
    let said = [("codex", both), ("a", named), ("b", by_slug), ("other", unnamed)];
    let quota = quota(&answer(&said));
    assert_eq!(
      quota.limits,
      [
        used(Some(300), None, 7),
        used(Some(WEEK), None, 61),
        used(Some(300), Some("GPT-Other"), 3),
        used(Some(WEEK), Some("GPT-Other"), 100),
        used(Some(300), Some("gpt-more"), 1),
        used(Some(300), Some("other"), 2),
      ]
    );
    assert_eq!(
      quota.credits,
      Some(Credits::Left(Amount(587_041_235))),
      "those of the account count"
    );
  }

  #[test]
  fn codex_usage_keeps_the_rest_when_something_has_changed() {
    let with = |change: &dyn Fn(&mut Value)| {
      let mut said = of_all();
      change(&mut said);
      quota(&answer(&[("codex", said)]))
    };
    let credits = Some(Credits::Left(Amount(587_041_235)));
    for nothing in [json!(null), json!("a lot"), json!({"usedPercent": null})] {
      let changed = with(&|said| said["primary"] = nothing.clone());
      assert_eq!((changed.limits, changed.credits), (Vec::new(), credits), "{nothing}");
    }
    for nothing in [json!(null), json!(0), json!("week")] {
      let changed = with(&|said| said["primary"]["windowDurationMins"] = nothing.clone());
      assert_eq!(changed.limits, [used(None, None, 61)], "{nothing}");
    }
    let changed = with(&|said| said["primary"]["resetsAt"] = json!(null));
    assert_eq!(changed.limits[0].resets, None);
    for (said, expected) in [
      (json!(null), None),
      (json!({"hasCredits": false, "unlimited": false, "balance": "0"}), None),
      (json!({"hasCredits": true, "unlimited": false, "balance": null}), None),
      (
        json!({"hasCredits": true, "balance": "0.00"}),
        Some(Credits::Left(Amount(0))),
      ),
      (json!({"balance": 12.5}), Some(Credits::Left(Amount(12_500_000)))),
      (
        json!({"hasCredits": true, "unlimited": true, "balance": null}),
        Some(Credits::Unlimited),
      ),
    ] {
      let changed = with(&|all| all["credits"] = said.clone());
      assert_eq!((changed.limits.len(), changed.credits), (1, expected), "{said}");
    }

    let mut without = answer(&[]);
    for nothing in [json!({}), json!(null), json!([1]), json!({"codex": null})] {
      without["rateLimitsByLimitId"] = nothing;
      assert_eq!(quota(&without).limits, [used(Some(WEEK), None, 61)], "{without}");
    }
    without["rateLimits"] = json!(null);
    assert_eq!(quota(&without), Quota::default());
    assert_eq!(quota(&json!(null)), Quota::default());
  }
}
