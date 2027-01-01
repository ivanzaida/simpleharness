use serde_json::Value;
use simpleharness_link::agent::{Amount, ExtraUsage, Quota, UsedLimit};
use simpleharness_link::told;
use tokio::time::timeout;

use super::{ClaudeCode, NO_MODEL, OF_FABLE, limited, unwritten};
use crate::agent::AgentError;
use crate::agent::usage::{amount, currency, in_order, milliseconds, no_answer, not_known, percent};
use crate::halves;

const NAME: &str = "Claude Code";
const SESSION: u64 = 5 * 60;
const WEEK: u64 = 7 * 24 * 60;

impl ClaudeCode {
  pub(super) async fn asked_for_usage(&self) -> Result<Option<Quota>, AgentError> {
    if self.endpoint.is_some() {
      return Ok(None);
    }
    self.account().await?;
    let report = timeout(self.usage_wait, self.usage_report()).await;
    let quota = report.map_err(|_| no_answer(NAME))??.map(|report| quota(&report));
    match quota.filter(|quota| *quota != Quota::default()) {
      Some(quota) => Ok(Some(quota)),
      None => Err(not_known(NAME)),
    }
  }

  async fn usage_report(&self) -> Result<Option<Value>, AgentError> {
    tokio::fs::create_dir_all(&self.empty).await.map_err(unwritten)?;
    let mut running = self
      .printing(Some(&self.empty)).await?
      .args(["-p", "/usage", "--output-format", "stream-json", "--verbose"])
      .args(["--tools", "", "--strict-mcp-config", "--setting-sources", ""])
      .arg("--no-session-persistence")
      // As for a turn: a folder above ours can belong to a repository.
      .env("GIT_DIR", self.empty.join("no-repository"))
      .start()?;
    let first = running.next_line().await?;
    // A Claude Code that does not know `/usage` hands it to the model as a prompt, some 20 to 50 ms after this line.
    // Dropping the program ends it at once.
    if first.is_some_and(|line| !knows_usage(&line)) {
      return Err(AgentError::Failed(told!("claude_code.too_old_for_usage")));
    }
    let mut report = None;
    while let Some(line) = running.next_line().await? {
      let mut line = halves::read::<Value>(&line).unwrap_or_default();
      if line["type"] != "assistant" || line["message"]["model"] != NO_MODEL {
        continue;
      }
      if let Some(said) = line.get_mut("usage_report") {
        report = Some(said.take());
        break;
      }
    }
    // It may still be writing to the account's folder.
    running.finish().await;
    Ok(report)
  }
}

fn knows_usage(first: &str) -> bool {
  let line = halves::read::<Value>(first).unwrap_or_default();
  let commands = line["slash_commands"].as_array();
  line["subtype"] == "init" && commands.is_some_and(|commands| commands.iter().any(|command| command == "usage"))
}

fn quota(report: &Value) -> Quota {
  let said = &report["rate_limits"];
  let limits = said["limits"].as_array().into_iter().flatten();
  Quota {
    limits: in_order(limits.filter_map(limit)),
    extra: extra(&said["extra_usage"]),
    ..Quota::default()
  }
}

fn limit(said: &Value) -> Option<UsedLimit> {
  let model = said["scope"]["model"]["display_name"].as_str();
  if model.is_none() && is_of_a_part(said) {
    return None;
  }
  let words = [&said["group"], &said["kind"]].into_iter().filter_map(Value::as_str);
  let mut lengths = words.filter_map(|word| match word {
    "session" => Some(SESSION),
    word if word.starts_with("weekly") => Some(WEEK),
    _ => None,
  });
  let resets = said["resets_at"].as_str().and_then(|time| time.parse().ok());
  Some(UsedLimit {
    length_in_minutes: lengths.next(),
    model: model.map(|name| limited(&name.to_ascii_lowercase()).unwrap_or(name).into()),
    percent: percent(&said["percent"], 100)?,
    resets: resets.and_then(|time: jiff::Timestamp| u64::try_from(time.as_millisecond()).ok()),
  })
}

/// Besides a model there is a "surface". Whatever such a limit is of, it is not the one of the whole account.
fn is_of_a_part(said: &Value) -> bool {
  match &said["scope"] {
    Value::Null => said["kind"] == "weekly_scoped",
    Value::Object(scope) => scope.values().any(|part| !part.is_null()),
    _ => true,
  }
}

fn extra(said: &Value) -> Option<ExtraUsage> {
  if said["is_enabled"] != true {
    return None;
  }
  let cents = |said: &Value| amount(said).map(|Amount(cents)| Amount(cents / 100));
  Some(ExtraUsage {
    currency: currency(&said["currency"])?,
    spent: cents(&said["used_credits"])?,
    of: cents(&said["monthly_limit"]),
  })
}

/// Often a turn hears of a limit without the share.
pub(super) fn renewed(said: &Value) -> Option<UsedLimit> {
  let (minutes, model) = match said["rateLimitType"].as_str()? {
    "five_hour" => (SESSION, None),
    "seven_day" => (WEEK, None),
    "seven_day_opus" => (WEEK, Some("Opus")),
    // On some plans this is the weekly limit of everything. `/usage` names none of Sonnet there, so none is renewed.
    "seven_day_sonnet" => (WEEK, Some("Sonnet")),
    OF_FABLE => (WEEK, Some("Fable")),
    _ => return None,
  };
  Some(UsedLimit {
    length_in_minutes: Some(minutes),
    model: model.map(Into::into),
    percent: percent(&said["utilization"], 1)?,
    resets: milliseconds(&said["resetsAt"]),
  })
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  fn report() -> Value {
    json!({
      "rate_limits": {
        "limits": [
          {"kind": "weekly_scoped", "group": "weekly", "percent": 12, "resets_at": "2026-12-28T09:00:00+00:00",
            "scope": {"model": {"display_name": "Fable"}, "surface": null}, "severity": "normal", "is_active": false},
          {"kind": "weekly_all", "group": "weekly", "percent": 71.9, "resets_at": "2026-12-28T10:00:00+01:00",
            "scope": null, "severity": "normal", "is_active": true},
          {"kind": "session", "group": "session", "percent": 46, "resets_at": "2026-12-24T16:40:00+00:00",
            "scope": null, "severity": "normal", "is_active": false},
        ],
        "extra_usage": {
          "is_enabled": true, "monthly_limit": 2000, "used_credits": 320, "utilization": 16, "currency": "USD",
        },
      },
      "session": {"total_cost_usd": 0},
    })
  }

  fn used(minutes: u64, model: Option<&str>, percent: u8, resets: u64) -> UsedLimit {
    UsedLimit {
      length_in_minutes: Some(minutes),
      model: model.map(Into::into),
      percent,
      resets: Some(resets),
    }
  }

  #[test]
  fn claude_code_usage_is_read_from_its_report() {
    let monday = 1_798_448_400_000;
    let quota = quota(&report());
    assert_eq!(
      quota.limits,
      [
        used(SESSION, None, 46, 1_798_130_400_000),
        used(WEEK, None, 71, monday),
        used(WEEK, Some("Fable"), 12, monday),
      ]
    );
    let extra = ExtraUsage {
      currency: "USD".into(),
      spent: Amount(3_200_000),
      of: Some(Amount(20_000_000)),
    };
    assert_eq!(quota.extra, Some(extra));
    assert_eq!((quota.money, quota.credits), (Vec::new(), None));
  }

  #[test]
  fn claude_code_usage_keeps_the_rest_when_something_has_changed() {
    let with = |change: &dyn Fn(&mut Value)| {
      let mut report = report();
      change(&mut report["rate_limits"]);
      quota(&report)
    };
    let shares = |quota: &Quota| quota.limits.iter().map(|limit| limit.percent).collect::<Vec<_>>();

    for nothing in [json!(null), json!("a lot"), json!(-1), json!({"used": 46})] {
      let changed = with(&|said| said["limits"][2]["percent"] = nothing.clone());
      assert_eq!(
        shares(&changed),
        [71, 12],
        "{nothing}: a limit without a share is not one with nothing used"
      );
      assert!(changed.extra.is_some());
    }
    for nothing in [json!(null), json!("soon"), json!(5), json!("1812-01-01T00:00:00Z")] {
      let changed = with(&|said| said["limits"][2]["resets_at"] = nothing.clone());
      assert_eq!(
        (shares(&changed), changed.limits[0].resets),
        (vec![46, 71, 12], None),
        "{nothing}"
      );
    }
    let changed = with(&|said| said["limits"][2] = json!({"kind": "monthly", "percent": 130}));
    let other = UsedLimit {
      length_in_minutes: None,
      model: None,
      percent: 100,
      resets: None,
    };
    assert_eq!(changed.limits[1], other);

    for scope in [json!({"model": null, "surface": "web"}), json!(null), json!("web")] {
      let changed = with(&|said| said["limits"][0]["scope"] = scope.clone());
      assert_eq!(
        shares(&changed),
        [46, 71],
        "{scope}: it is not a second one of the account"
      );
    }
    for name in ["Opus", "Claude Opus", "Claude Opus 5.6"] {
      let changed = with(&|said| said["limits"][0]["scope"]["model"]["display_name"] = json!(name));
      assert_eq!(changed.limits[2].model.as_deref(), Some("Opus"), "{name}");
    }
    let changed = with(&|said| said["limits"][1]["scope"] = json!({"model": null, "surface": null}));
    assert_eq!(shares(&changed), [46, 71, 12]);

    for limits in [json!(null), json!([]), json!({"session": 1})] {
      let changed = with(&|said| said["limits"] = limits.clone());
      assert!(changed.limits.is_empty() && changed.extra.is_some(), "{limits}");
    }
    let without_a_most = with(&|said| said["extra_usage"]["monthly_limit"] = json!(null));
    assert_eq!(without_a_most.extra.unwrap().of, None);
    for (field, value) in [
      ("is_enabled", json!(false)),
      ("is_enabled", json!(null)),
      ("used_credits", json!(null)),
      ("currency", json!(null)),
    ] {
      let changed = with(&|said| said["extra_usage"][field] = value.clone());
      assert_eq!((shares(&changed), changed.extra), (vec![46, 71, 12], None), "{field}");
    }
    for nothing in [json!(null), json!({"rate_limits": null}), json!([1]), json!("none")] {
      assert_eq!(quota(&nothing), Quota::default(), "{nothing}");
    }
  }

  #[test]
  fn claude_code_usage_of_one_limit_is_renewed_by_a_turn() {
    let said = |kind: &str| json!({"rateLimitType": kind, "resetsAt": 1_798_130_400, "utilization": 0.57});
    let resets = 1_798_130_400_000;
    for (kind, expected) in [
      ("five_hour", used(SESSION, None, 57, resets)),
      ("seven_day", used(WEEK, None, 57, resets)),
      ("seven_day_opus", used(WEEK, Some("Opus"), 57, resets)),
      ("seven_day_sonnet", used(WEEK, Some("Sonnet"), 57, resets)),
      (OF_FABLE, used(WEEK, Some("Fable"), 57, resets)),
    ] {
      assert_eq!(renewed(&said(kind)), Some(expected), "{kind}");
    }
    assert_eq!(renewed(&said("overage")), None);
    assert_eq!(
      renewed(&json!({"rateLimitType": "five_hour", "resetsAt": 1_798_130_400})),
      None
    );
    assert_eq!(renewed(&json!({"status": "rejected"})), None);
    assert_eq!(renewed(&json!(null)), None);
  }

  #[test]
  fn claude_code_knows_usage_only_if_its_first_line_names_it() {
    let first = |commands: Value| json!({"type": "system", "subtype": "init", "slash_commands": commands}).to_string();
    assert!(knows_usage(&first(json!(["clear", "usage"]))));
    for other in [json!(["clear", "usage-report"]), json!([]), json!(null), json!("usage")] {
      assert!(!knows_usage(&first(other.clone())), "{other}");
    }
    for other in [
      r#"{"type":"system","subtype":"hook","slash_commands":["usage"]}"#,
      "usage",
      "",
    ] {
      assert!(!knows_usage(other), "{other}");
    }
  }
}
