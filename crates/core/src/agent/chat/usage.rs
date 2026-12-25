use reqwest::StatusCode;
use serde_json::Value;
use simpleharness_link::agent::{Amount, Money, Quota};
use simpleharness_link::told;

use super::models::Maker;
use super::{ChatApi, SHORT_TIMEOUT};
use crate::agent::AgentError;
use crate::agent::usage::{amount, currency};
use crate::halves;

impl ChatApi {
  pub(super) async fn asked_for_usage(&self) -> Result<Option<Quota>, AgentError> {
    let quota = match self.maker {
      Maker::DeepSeek => balance(&self.looked_up(&self.account_url()).await?),
      Maker::OpenRouter => self.credits().await?,
      Maker::Other => return Ok(None),
    };
    match quota.money.is_empty() {
      true => Err(self.failed(told!("chat_api.money_not_known", name = &self.name))),
      false => Ok(Some(quota)),
    }
  }

  async fn credits(&self) -> Result<Quota, AgentError> {
    let credits = format!("{}/credits", self.base_url);
    let (left, is_of_the_account, unknown) = match self.look_at(&credits).await? {
      Ok(said) => {
        let said = &said["data"];
        let left = amount(&said["total_credits"]).zip(amount(&said["total_usage"]));
        let left = left.and_then(|(Amount(all), Amount(used))| all.checked_sub(used).map(Amount));
        (left, true, told!("chat_api.money_not_known", name = &self.name))
      }
      // Only some keys may see the money of the account. The others know what they may spend themselves, if that is set.
      Err(StatusCode::FORBIDDEN) => {
        let said = self.looked_up(&self.account_url()).await?;
        let left = amount(&said["data"]["limit_remaining"]);
        (left, false, told!("chat_api.money_not_for_this_key", name = &self.name))
      }
      Err(status) => return Err(self.refused_with(status)),
    };
    let left = left.ok_or_else(|| self.failed(unknown))?;
    Ok(Quota {
      money: vec![Money {
        currency: "USD".into(),
        left,
        paid_in: None,
        given: None,
      }],
      account_can_pay: is_of_the_account && left > Amount(0),
      ..Quota::default()
    })
  }

  fn account_url(&self) -> String {
    self.maker.account_url(&self.base_url)
  }

  async fn looked_up(&self, url: &str) -> Result<Value, AgentError> {
    self.look_at(url).await?.map_err(|status| self.refused_with(status))
  }

  /// Without the words of a refusal, not even in the log: an account can be named in them.
  async fn look_at(&self, url: &str) -> Result<Result<Value, StatusCode>, AgentError> {
    let request = self.client()?.get(url).timeout(SHORT_TIMEOUT);
    let response = request.send().await.map_err(|error| self.unreachable(&error))?;
    match response.status() {
      StatusCode::UNAUTHORIZED => Err(AgentError::KeyRefused {
        provider: self.name.clone(),
      }),
      status if status.is_success() => {
        let said = response.bytes().await.map_err(|error| self.unreachable(&error))?;
        Ok(Ok(halves::read(&said).unwrap_or_default()))
      }
      status => Ok(Err(status)),
    }
  }

  fn refused_with(&self, status: StatusCode) -> AgentError {
    let (name, code) = (&self.name, status.to_string());
    self.failed(
      match status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        true => told!("chat_api.overloaded", name, status = code),
        false => told!("chat_api.refused", name, status = code),
      },
    )
  }
}

fn balance(said: &Value) -> Quota {
  let each = said["balance_infos"].as_array().into_iter().flatten();
  let each = each.filter_map(|said| {
    Some(Money {
      currency: currency(&said["currency"])?,
      left: amount(&said["total_balance"])?,
      paid_in: amount(&said["topped_up_balance"]),
      given: amount(&said["granted_balance"]),
    })
  });
  let mut money: Vec<_> = each.collect();
  let has_some = money.iter().any(|money| money.left > Amount(0));
  if has_some {
    money.retain(|money| money.left != Amount(0));
  }
  Quota {
    money,
    // What is left can be too little for a turn, and then `is_available` is false.
    account_can_pay: has_some && said["is_available"] != false,
    ..Quota::default()
  }
}

#[cfg(test)]
mod tests {
  use std::collections::HashMap;
  use std::sync::{Arc, Mutex};

  use axum::Router;
  use axum::extract::Request;
  use serde_json::json;
  use tokio_util::task::AbortOnDropHandle;

  use super::*;
  use crate::secret::Secret;

  const KEY: &str = "sk-made-up";
  const SOMEBODY: &str = "somebody@example.com";

  struct Server {
    api: ChatApi,
    asked: Arc<Mutex<Vec<String>>>,
    _serving: AbortOnDropHandle<()>,
  }

  impl Server {
    async fn of(maker: Maker, answers: &[(&str, u16, Value)]) -> Self {
      let answers = answers
        .iter()
        .map(|(path, status, body)| ((*path).to_owned(), (*status, body.to_string())));
      let (answers, asked): (HashMap<_, _>, Arc<Mutex<Vec<_>>>) = (answers.collect(), Arc::default());
      let log = asked.clone();
      let router = Router::new().fallback(move |request: Request| async move {
        let path = request.uri().path().to_owned();
        let is_allowed = request.headers()["authorization"] == format!("Bearer {KEY}").as_str();
        log.lock().unwrap().push(format!("{} {path}", request.method()));
        let (status, body) = answers.get(&path).cloned().unwrap_or((404, String::new()));
        let status = if is_allowed { status } else { 401 };
        (axum::http::StatusCode::from_u16(status).unwrap(), body)
      });
      let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
      let url = format!("http://{}/v1", listener.local_addr().unwrap());
      let serving = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
      let mut api = ChatApi::new("The maker", &url, Secret::new(KEY));
      api.maker = maker;
      Self {
        api,
        asked,
        _serving: AbortOnDropHandle::new(serving),
      }
    }

    async fn money(&self) -> Result<Vec<Money>, AgentError> {
      let quota = self.api.asked_for_usage().await?.expect("this one says it");
      assert_eq!((quota.limits, quota.extra, quota.credits), (Vec::new(), None, None));
      Ok(quota.money)
    }

    async fn why(&self) -> String {
      let why = self.money().await.unwrap_err().to_string();
      assert!(!why.contains(KEY) && !why.contains(SOMEBODY), "{why}");
      why
    }

    fn asked(&self) -> Vec<String> {
      std::mem::take(&mut *self.asked.lock().unwrap())
    }
  }

  async fn deepseek(infos: Value) -> Server {
    let said = json!({"is_available": true, "balance_infos": infos});
    Server::of(Maker::DeepSeek, &[("/user/balance", 200, said)]).await
  }

  fn info(currency: &str, total: &str, granted: &str, topped_up: &str) -> Value {
    json!({
      "currency": currency, "total_balance": total, "granted_balance": granted, "topped_up_balance": topped_up,
    })
  }

  fn money(currency: &str, left: i64, given: i64, paid_in: i64) -> Money {
    Money {
      currency: currency.into(),
      left: Amount(left),
      paid_in: Some(Amount(paid_in)),
      given: Some(Amount(given)),
    }
  }

  #[tokio::test]
  async fn chat_usage_of_deepseek_is_its_money() {
    let server = deepseek(json!([info("USD", "8.42", "2.00", "6.42")])).await;
    assert_eq!(
      server.money().await.unwrap(),
      [money("USD", 8_420_000, 2_000_000, 6_420_000)]
    );
    assert_eq!(server.asked(), ["GET /user/balance"]);
  }

  #[tokio::test]
  async fn chat_usage_of_deepseek_leaves_out_a_currency_with_nothing_beside_one_with_something() {
    let nothing = |currency| info(currency, "0.00", "0.00", "0.00");
    let some = info("CNY", "56.10", "0.00", "56.10");
    let owed = info("USD", "-0.50", "0.00", "-0.50");
    for (infos, expected) in [
      (json!([some, info("USD", "0.004", "0", "0.004")]), vec!["CNY", "USD"]),
      (json!([nothing("USD"), some]), vec!["CNY"]),
      (json!([some, owed]), vec!["CNY", "USD"]),
      (json!([nothing("USD"), nothing("CNY")]), vec!["USD", "CNY"]),
      (json!([nothing("CNY"), owed]), vec!["CNY", "USD"]),
    ] {
      let told = deepseek(infos.clone()).await.money().await.unwrap();
      let currencies: Vec<_> = told.iter().map(|money| &*money.currency).collect();
      assert_eq!(currencies, expected, "{infos}");
    }
  }

  #[tokio::test]
  async fn chat_usage_of_deepseek_keeps_the_rest_when_something_has_changed() {
    let less = json!([{"currency": "USD", "total_balance": 8.42, "granted_balance": null}, {"currency": "CNY"}, 5]);
    let expected = Money {
      currency: "USD".into(),
      left: Amount(8_420_000),
      paid_in: None,
      given: None,
    };
    assert_eq!(deepseek(less).await.money().await.unwrap(), [expected]);
    for nothing in [json!([]), json!(null), json!([{"total_balance": "8.42"}])] {
      let why = deepseek(nothing.clone()).await.why().await;
      assert_eq!(why, "The maker didn’t say how much money is left", "{nothing}");
    }
  }

  #[tokio::test]
  async fn chat_usage_of_openrouter_is_what_was_bought_less_what_was_used() {
    let of = async |answers: &[(&str, u16, Value)]| Server::of(Maker::OpenRouter, answers).await;
    let left = |left| Money {
      currency: "USD".into(),
      left: Amount(left),
      paid_in: None,
      given: None,
    };
    let credits = |all: Value, used: Value| json!({"data": {"total_credits": all, "total_usage": used}});
    let server = of(&[("/v1/credits", 200, credits(json!(25), json!(10.800000001)))]).await;
    assert_eq!(server.money().await.unwrap(), [left(14_200_000)]);
    assert_eq!(server.asked(), ["GET /v1/credits"]);
    let server = of(&[("/v1/credits", 200, credits(json!(5), json!(5.25)))]).await;
    assert_eq!(server.money().await.unwrap(), [left(-250_000)]);
    let server = of(&[("/v1/credits", 200, credits(json!(5), json!(null)))]).await;
    assert_eq!(server.why().await, "The maker didn’t say how much money is left");

    let refused = || json!({"error": {"message": "Only management keys", "code": 403}, "user_id": SOMEBODY});
    let key = |left: Value| json!({"data": {"label": KEY, "limit_remaining": left}});
    let server = of(&[("/v1/credits", 403, refused()), ("/v1/key", 200, key(json!(4.5)))]).await;
    assert_eq!(server.money().await.unwrap(), [left(4_500_000)]);
    assert_eq!(server.asked(), ["GET /v1/credits", "GET /v1/key"]);
    let server = of(&[("/v1/credits", 403, refused()), ("/v1/key", 200, key(json!(null)))]).await;
    let why = "The maker doesn’t let this key see how much money is left";
    assert_eq!(
      server.why().await,
      why,
      "without a limit of its own there is no number, and not 0"
    );
    let server = of(&[("/v1/credits", 403, refused()), ("/v1/key", 403, refused())]).await;
    assert_eq!(server.why().await, "The maker refused the request (403 Forbidden).");
  }

  #[tokio::test]
  async fn chat_usage_knows_only_from_the_account_itself_that_it_can_pay() {
    let balance = |is_available: Value, left: &str| {
      let said = json!({"is_available": is_available, "balance_infos": [info("USD", left, "0.00", left)]});
      vec![("/user/balance", 200, said)]
    };
    let credits = |all: Value| {
      let said = json!({"data": {"total_credits": all, "total_usage": 5}});
      vec![("/v1/credits", 200, said)]
    };
    let key_may_spend = |left: Value| {
      let said = json!({"data": {"limit_remaining": left}});
      vec![("/v1/credits", 403, json!({})), ("/v1/key", 200, said)]
    };
    for (maker, answers, can_pay) in [
      (Maker::DeepSeek, balance(json!(true), "8.42"), true),
      (Maker::DeepSeek, balance(json!(null), "8.42"), true),
      (Maker::DeepSeek, balance(json!(true), "0.00"), false),
      (Maker::DeepSeek, balance(json!(true), "-0.50"), false),
      (Maker::DeepSeek, balance(json!(false), "0.01"), false),
      (Maker::OpenRouter, credits(json!(25)), true),
      (Maker::OpenRouter, credits(json!(5)), false),
      (Maker::OpenRouter, key_may_spend(json!(10)), false),
    ] {
      let quota = Server::of(maker, &answers).await.api.asked_for_usage().await;
      assert_eq!(quota.unwrap().unwrap().account_can_pay, can_pay, "{answers:?}");
    }
  }

  #[tokio::test]
  async fn chat_usage_says_why_it_was_refused_without_naming_the_account() {
    for maker in [Maker::DeepSeek, Maker::OpenRouter] {
      for (status, expected) in [
        (400, "The maker refused the request (400 Bad Request)."),
        (404, "The maker refused the request (404 Not Found)."),
        (402, "The maker refused the request (402 Payment Required)."),
        (
          429,
          "The maker has a fault or is overloaded. Try again later (429 Too Many Requests).",
        ),
        (
          503,
          "The maker has a fault or is overloaded. Try again later (503 Service Unavailable).",
        ),
      ] {
        let said = json!({"error": {"message": format!("{SOMEBODY} with {KEY} may not")}});
        let paths = ["/user/balance", "/v1/credits"].map(|path| (path, status, said.clone()));
        let server = Server::of(maker, &paths).await;
        assert_eq!(server.why().await, expected);
        assert_eq!(server.asked().len(), 1, "a person who wants to know asks again");
      }
      let mut server = Server::of(maker, &[]).await;
      server.api.key = Secret::new("another");
      let why = server.api.asked_for_usage().await.unwrap_err();
      assert!(
        matches!(&why, AgentError::KeyRefused { provider } if provider == "The maker"),
        "{why}"
      );
      drop(server._serving);
      server.api.base_url = "http://127.0.0.1:9/v1".into();
      let why = server.api.asked_for_usage().await.unwrap_err().to_string();
      assert!(why.starts_with("The maker cannot be reached"), "{why}");
    }
  }

  #[tokio::test]
  async fn chat_usage_of_an_unknown_api_is_not_asked_for() {
    let server = Server::of(Maker::Other, &[]).await;
    assert_eq!(server.api.asked_for_usage().await.unwrap(), None);
    assert_eq!(server.asked(), [""; 0]);
  }
}
