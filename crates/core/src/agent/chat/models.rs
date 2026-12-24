use reqwest::Url;
use serde_json::Value;
use simpleharness_link::settings::{AgentKind, deepseek};

use crate::agent::Model;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
  DeepSeek,
  OpenRouter,
  Other,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Known {
  pub id: &'static str,
  pub efforts: &'static [&'static str],
  pub context_window: u64,
  pub sees: bool,
}

/// The default comes first. From api-docs.deepseek.com as of 2026-12-22.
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

  pub fn default_model(self) -> Option<&'static str> {
    self.known().first().map(|known| known.id)
  }

  pub fn account_url(self, base_url: &str) -> String {
    match self {
      // This path has no version in it, and `base_url` may have one.
      Self::DeepSeek => match Url::parse(base_url).and_then(|url| url.join("/user/balance")) {
        Ok(url) => url.into(),
        Err(_) => format!("{base_url}/user/balance"),
      },
      // Its list of models is open to everybody, so it does not tell whether the key is good.
      Self::OpenRouter => format!("{base_url}/key"),
      Self::Other => models_url(base_url),
    }
  }

  pub fn tells_balance(self) -> bool {
    self == Self::DeepSeek
  }

  /// `sees` says whether a model that is not known here is sent pictures at all.
  pub fn models(self, body: &Value, sees: bool) -> Vec<Model> {
    let listed = body["data"].as_array().into_iter().flatten();
    let mut models: Vec<_> = listed.filter_map(|listed| self.listed(listed, sees)).collect();
    models.sort_by_key(|model| Some(model.id.as_str()) != self.default_model());
    models
  }

  fn listed(self, listed: &Value, sees: bool) -> Option<Model> {
    let id = listed["id"].as_str()?;
    let known = self.model(id);
    let efforts = listed["effort"]["supported_levels"].as_array();
    let efforts = efforts.map(|efforts| efforts.iter().filter_map(Value::as_str).map(Into::into).collect());
    let window = listed["context_window"].as_u64().or(listed["context_length"].as_u64());
    // OpenRouter has them one step further down.
    let kinds = [&listed["input_modalities"], &listed["architecture"]["input_modalities"]];
    let kinds = kinds.into_iter().find_map(Value::as_array);
    let said = || kinds.map(|kinds| kinds.iter().any(|kind| kind == "image"));
    Some(Model {
      id: id.into(),
      name: listed["name"].as_str().unwrap_or(id).into(),
      efforts: efforts.unwrap_or_else(|| {
        let known = known.map_or(&[][..], |known| known.efforts);
        known.iter().map(|&effort| effort.into()).collect()
      }),
      context_window: window.or(known.map(|known| known.context_window)),
      limited_as: None,
      sees_pictures: match known {
        Some(known) => Some(known.sees),
        None if !sees => Some(false),
        None => said(),
      },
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
  fn chat_knows_which_models_see_pictures() {
    let kinds = |id: &str, kinds: &[&str]| json!({"id": id, "input_modalities": kinds});
    let body = json!({"data": [
      kinds("blind", &["text"]), kinds("sees", &["text", "image"]), {"id": "silent"},
      {"id": "far-down", "architecture": {"input_modalities": ["image", "text"], "modality": "text+image->text"}},
      {"id": "odd", "input_modalities": "image"},
      kinds("deepseek-flash", &["text"]), kinds("deepseek-v4-pro", &["text", "image"]),
    ]});
    let sees = |maker: Maker, sees| -> Vec<_> {
      let models = maker.models(&body, sees).into_iter();
      models.map(|model| (model.id, model.sees_pictures)).collect()
    };
    let named =
      |models: &[(&str, Option<bool>)]| -> Vec<_> { models.iter().map(|&(id, sees)| (id.to_owned(), sees)).collect() };
    let others = [
      ("blind", Some(false)),
      ("sees", Some(true)),
      ("silent", None),
      ("far-down", Some(true)),
      ("odd", None),
    ];
    let deepseek = [("deepseek-flash", Some(true)), ("deepseek-v4-pro", Some(false))];
    assert_eq!(sees(Maker::Other, true)[..5], named(&others));
    assert!(sees(Maker::Other, false).iter().all(|(_, sees)| *sees == Some(false)));
    // The runner sends these what the documentation says, so the list does not count.
    for on in [true, false] {
      let models = sees(Maker::DeepSeek, on);
      let known = models.into_iter().filter(|(id, _)| id.starts_with("deepseek"));
      assert_eq!(known.collect::<Vec<_>>(), named(&deepseek));
    }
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

  #[test]
  fn chat_knows_the_models_of_deepseek_from_its_documentation() {
    let body = json!({"object": "list", "data": [{"id": "deepseek-v4-pro"}, {"id": "new"}, {"id": "deepseek-flash"}]});
    let models = Maker::DeepSeek.models(&body, true);
    let ids: Vec<_> = models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(ids, ["deepseek-flash", "deepseek-v4-pro", "new"]);
    for model in &models[..2] {
      assert_eq!(model.efforts, ["low", "high", "max"]);
      assert_eq!(model.context_window, Some(1_048_576));
    }
    assert_eq!((&models[2].efforts[..], models[2].context_window), (&[][..], None));
    assert_eq!(Maker::Other.models(&body, true)[0].context_window, None);
  }
}
