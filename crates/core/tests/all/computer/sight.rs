use simpleharness_core::agent::{Agent, ChatApi, ClaudeCode, Codex};
use simpleharness_core::hands::Largest;
use simpleharness_core::secret::Secret;

fn sees(agent: &dyn Agent, model: Option<&str>) -> Option<(usize, usize)> {
  let Largest { side, pixels } = agent.sight(model)?;
  Some((side as usize, pixels as usize))
}

#[test]
fn computer_gives_each_model_pictures_in_its_size_or_none() {
  let data = tempfile::tempdir().unwrap();
  let api = |address: &str| ChatApi::new("Api", address, Secret::new(""));
  let (of_claude, of_openai) = (Some((1920, 1920 * 1080)), Some((1600, 1600 * 900)));
  let of_deepseek = Some((1920, 1300 * 1300));
  assert_eq!(sees(&ClaudeCode::new(None, data.path()), None), of_claude);
  assert_eq!(sees(&Codex::new(None, data.path()), None), of_openai);

  // What its maker says of a model counts, whatever the person has set for the account.
  for set in [false, true] {
    let deepseek = api("https://api.deepseek.com").with_sight(set);
    assert_eq!(sees(&deepseek, None), of_deepseek);
    assert_eq!(sees(&deepseek, Some("deepseek-flash")), of_deepseek);
    assert_eq!(sees(&deepseek, Some("deepseek-v4-pro")), None);
  }
  for address in ["https://openrouter.ai/api/v1", "http://127.0.0.1:1/v1"] {
    assert_eq!(sees(&api(address).with_sight(true), Some("some/model")), of_openai);
    assert_eq!(sees(&api(address).with_sight(false), Some("some/model")), None);
  }
}
