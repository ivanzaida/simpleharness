//! What we know of an API by its address, and the list of its models.

use reqwest::Url;
use serde_json::Value;
use simpleharness_link::settings::{AgentKind, deepseek};

use crate::agent::Model;

/// Whose API it is, where that makes a difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
  DeepSeek,
  OpenRouter,
  /// All that we know is that it speaks like OpenAI's.
  Other,
}

/// A model as its maker describes it.
#[derive(Debug, PartialEq, Eq)]
pub struct Known {
  pub id: &'static str,
  pub efforts: &'static [&'static str],
  pub context_window: u64,
  /// Can look at pictures.
  pub sees: bool,
}

/// From "Models & Pricing" and "Thinking Mode" on api-docs.deepseek.com as they were on 2026-12-22, the default first. The
/// API takes some more efforts for the sake of other programs, and maps them to these.
const DEEPSEEK: [Known; 2] = [
  Known {
    id: "deepseek-flash",
    efforts: &["low", "high", "max"],
    context_window: 1 << 20,
    sees: true,
  },
  Known {
    id: "deepseek-v4-pro",
    efforts: &["low", "high", "max"],
    context_window: 1 << 20,
    sees: false,
  },
];

impl Maker {
  pub fn at(base_url: &str) -> Self {
    let url = Url::parse(base_url).ok();
    let is_deepseek = |host| matches!(deepseek(), AgentKind::Api { address, .. } if address.host_str() == Some(host));
    match url.as_ref().and_then(Url::host_str) {
      Some(host) if is_deepseek(host) => Self::DeepSeek,
      Some("openrouter.ai") => Self::OpenRouter,
      _ => Self::Other,
    }
  }

  pub fn known(self) -> &'static [Known] {
    match self {
      Self::DeepSeek => &DEEPSEEK,
      Self::OpenRouter | Self::Other => &[],
    }
  }

  pub fn model(self, id: &str) -> Option<&'static Known> {
    self.known().iter().find(|known| known.id == id)
  }

  /// Only an API whose models we know is sure to have the one we would choose.
  pub fn default_model(self) -> Option<&'static str> {
    self.known().first().map(|known| known.id)
  }

  /// Where a good key gets an answer and a bad one a 401, without a model being asked.
  pub fn account_url(self, base_url: &str) -> String {
    match self {
      // It also says whether there is a balance left. The path has no version in it, and `base_url` may have one.
      Self::DeepSeek => match Url::parse(base_url).and_then(|url| url.join("/user/balance")) {
        Ok(url) => url.into(),
        Err(_) => format!("{base_url}/user/balance"),
      },
      // Its list of models is open to everybody.
      Self::OpenRouter => format!("{base_url}/key"),
      Self::Other => models_url(base_url),
    }
  }

  /// Whether the answer from [`Self::account_url`] says it when the balance is used up.
  pub fn tells_balance(self) -> bool {
    self == Self::DeepSeek
  }

  /// Reads the answer to [`models_url`]. Empty if it is no list of models.
  pub fn models(self, body: &Value) -> Vec<Model> {
    let listed = body["data"].as_array().into_iter().flatten();
    let mut models: Vec<_> = listed.filter_map(|listed| self.listed(listed)).collect();
    models.sort_by_key(|model| Some(model.id.as_str()) != self.default_model());
    models
  }

  /// OpenAI says no more than the `id`. The rest is what others add, and none has to be there.
  fn listed(self, listed: &Value) -> Option<Model> {
    let id = listed["id"].as_str()?;
    let known = self.model(id);
    let efforts = listed["effort"]["supported_levels"].as_array();
    let efforts = efforts.map(|efforts| efforts.iter().filter_map(Value::as_str).map(Into::into).collect());
    // DeepSeek has the first, OpenRouter the second.
    let window = listed["context_window"].as_u64().or(listed["context_length"].as_u64());
    Some(Model {
      id: id.into(),
      name: listed["name"].as_str().unwrap_or(id).into(),
      efforts: efforts.unwrap_or_else(|| {
        let known = known.map_or(&[][..], |known| known.efforts);
        known.iter().map(|&effort| effort.into()).collect()
      }),
      context_window: window.or(known.map(|known| known.context_window)),
    })
  }
}

pub fn models_url(base_url: &str) -> String {
  format!("{base_url}/models")
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  #[test]
  fn chat_knows_an_api_by_its_address_and_nothing_else() {
    assert_eq!(Maker::at("https://api.deepseek.com"), Maker::DeepSeek);
    assert_eq!(Maker::at("https://API.deepseek.com/v1"), Maker::DeepSeek);
    assert_eq!(Maker::at("https://openrouter.ai/api/v1"), Maker::OpenRouter);
    for other in [
      "https://api.deepseek.com.example.org",
      "http://127.0.0.1:11434/v1",
      "api.deepseek.com",
    ] {
      assert_eq!(Maker::at(other), Maker::Other);
      assert_eq!(Maker::at(other).default_model(), None);
    }
    assert_eq!(Maker::DeepSeek.default_model(), Some("deepseek-flash"));
  }

  #[test]
  fn chat_checks_a_key_where_it_is_looked_at() {
    let balance = "https://api.deepseek.com/user/balance";
    for base_url in ["https://api.deepseek.com", "https://api.deepseek.com/v1"] {
      assert_eq!(Maker::DeepSeek.account_url(base_url), balance);
    }
    let key = Maker::OpenRouter.account_url("https://openrouter.ai/api/v1");
    assert_eq!(key, "https://openrouter.ai/api/v1/key");
    assert_eq!(Maker::Other.account_url("http://a/v1"), "http://a/v1/models");
  }

  /// The API may leave out everything but the name.
  #[test]
  fn chat_knows_the_models_of_deepseek_from_its_documentation() {
    let body = json!({"object": "list", "data": [{"id": "deepseek-v4-pro"}, {"id": "new"}, {"id": "deepseek-flash"}]});
    let models = Maker::DeepSeek.models(&body);
    let ids: Vec<_> = models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(ids, ["deepseek-flash", "deepseek-v4-pro", "new"]);
    for model in &models[..2] {
      assert_eq!(model.efforts, ["low", "high", "max"]);
      assert_eq!(model.context_window, Some(1_048_576));
    }
    assert_eq!((&models[2].efforts[..], models[2].context_window), (&[][..], None));
    assert_eq!(Maker::Other.models(&body)[0].context_window, None);
  }
}
