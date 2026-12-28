use simpleharness_link::agent::Model;
use simpleharness_link::settings::AgentKind;

pub const CLAUDE: &str = "claude-opus-5-6";
pub const CODEX: &str = "gpt-6.3-astra";
pub const DEEPSEEK: &str = "deepseek-flash";
pub const OPENROUTER: &str = "anthropic/claude-sonnet-5.6";

const USUAL_WINDOW: u64 = 200_000;

/// The default first. An API that somebody adds lists none, like many do, so that the name has to be typed.
pub fn of(agent: &AgentKind) -> Vec<Model> {
  match agent {
    AgentKind::ClaudeCode { .. } => [
      (CLAUDE, "Opus 5.6"),
      ("claude-opus-5-5", "Opus 5.5"),
      ("claude-fable-5-2", "Fable 5.2"),
      ("claude-sonnet-5-6", "Sonnet 5.6"),
      ("claude-haiku-5-5", "Haiku 5.5"),
      ("claude-fable-5-1", "Fable 5.1"),
      ("claude-sonnet-5-5", "Sonnet 5.5"),
      ("claude-opus-5", "Opus 5"),
      ("claude-sonnet-5", "Sonnet 5"),
    ]
    .map(|(id, name)| model(id, name, &["low", "medium", "high", "xhigh", "max"], 1_000_000))
    .into(),
    AgentKind::Codex { .. } => [
      (CODEX, "GPT-6.3-Astra"),
      ("gpt-6.2-astra", "GPT-6.2-Astra"),
      ("gpt-6.2-sol", "GPT-6.2-Sol"),
      ("gpt-6.1-terra", "GPT-6.1-Terra"),
      ("gpt-6-luna", "GPT-6-Luna"),
      ("gpt-5.6-codex", "GPT-5.6-Codex"),
    ]
    .map(|(id, name)| model(id, name, &["low", "medium", "high", "xhigh"], 272_000))
    .into(),
    AgentKind::Api { name, .. } if name == "DeepSeek" => vec![
      model(DEEPSEEK, DEEPSEEK, &[], 1 << 20),
      Model {
        sees_pictures: Some(false),
        ..model("deepseek-v4-pro", "deepseek-v4-pro", &["high", "max"], 1 << 20)
      },
    ],
    AgentKind::Api { name, .. } if name == "OpenRouter" => many(),
    AgentKind::Api { .. } => Vec::new(),
  }
}

pub fn small(agent: &AgentKind) -> Option<Model> {
  let small = match agent {
    AgentKind::ClaudeCode { .. } => "claude-haiku-5-5",
    AgentKind::Codex { .. } => "gpt-6-luna",
    AgentKind::Api { .. } => DEEPSEEK,
  };
  of(agent).into_iter().find(|model| model.id == small)
}

pub fn window(agent: &AgentKind, model: Option<&str>) -> u64 {
  let models = of(agent);
  let named = models.iter().find(|known| Some(known.id.as_str()) == model);
  let window = named.or(models.first()).and_then(|model| model.context_window);
  window.unwrap_or(USUAL_WINDOW)
}

fn many() -> Vec<Model> {
  const MAKERS: [&str; 15] = [
    "Alder", "Birch", "Cedar", "Dogwood", "Elm", "Fir", "Ginkgo", "Hazel", "Ironwood", "Juniper", "Larch", "Maple",
    "Oak", "Poplar", "Rowan",
  ];
  const FAMILIES: [&str; 5] = ["Harbour", "Lantern", "Meadow", "Quarry", "Tide"];
  const SIZES: [(&str, u64); 4] = [
    ("Mini", 32_000),
    ("Small", 128_000),
    ("Large", USUAL_WINDOW),
    ("Large Thinking", 1_000_000),
  ];
  let known = [
    OPENROUTER,
    "anthropic/claude-sonnet-5.5",
    "google/gemini-4-pro",
    "meta-llama/llama-5-maverick",
    "mistralai/mistral-large-3",
    "openai/gpt-6.3-astra",
    "qwen/qwen3-coder",
    "x-ai/grok-5",
  ];
  let mut models: Vec<_> = known.map(|id| model(id, id, &[], USUAL_WINDOW)).into();
  for maker in MAKERS {
    for family in FAMILIES {
      for (size, window) in SIZES {
        let id = format!("{maker}/{family}-{size}").to_lowercase().replace(' ', "-");
        let efforts: &[&str] = if size.ends_with("Thinking") {
          &["low", "medium", "high"]
        } else {
          &[]
        };
        models.push(model(&id, &format!("{maker}: {family} {size}"), efforts, window));
      }
    }
  }
  models
}

fn model(id: &str, name: &str, efforts: &[&str], window: u64) -> Model {
  Model {
    id: id.into(),
    name: name.into(),
    efforts: efforts.iter().map(|&effort| effort.into()).collect(),
    context_window: Some(window),
    limited_as: None,
    sees_pictures: None,
  }
}
