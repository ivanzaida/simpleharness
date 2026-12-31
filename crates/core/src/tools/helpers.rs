use std::sync::Weak;

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::helpers::Helpers;
use crate::prompts;

pub(crate) const NAME: &str = "helpers";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  stop: Option<u32>,
  models: Option<String>,
  account: Option<String>,
  offset: Option<usize>,
}

pub struct ListHelpers(pub Weak<Helpers>);

impl Tool for ListHelpers {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      NAME,
      prompt!("tools/helpers"),
      json!({
        "type": "object",
        "properties": {
          "models": {"type":"string"},
          "account": {"type":"string"},
          "offset": {"type":"integer", "minimum":0},
          "stop": {
            "type": "integer",
            "minimum": 1,
          },
        },
        "additionalProperties": false,
      }),
    )
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments {
      stop,
      models,
      account,
      offset,
    } = arguments(call.arguments)?;
    if account.is_some() && models.is_none() {
      return Err("Give `models` with `account`.".into());
    }
    let helpers = self.0.upgrade().ok_or("This conversation is closed.")?;
    let act = match (stop, models, offset) {
      (None, Some(agent), offset) => Act::run(async move {
        helpers
          .list_models(&agent, account.as_deref(), offset.unwrap_or_default())
          .await
          .map(Into::into)
      }),
      (None, None, None) => Act::run(async move { Ok(helpers.list().await) }),
      (Some(_), _, Some(_)) => return Err("Give `models` with `offset`, without `stop`.".into()),
      (Some(_), Some(_), _) => return Err("Give either `models` or `stop`.".into()),
      (None, None, Some(_)) => return Err("Give `models` with `offset`.".into()),
      (Some(number), None, _) => Act::run(async move { helpers.stop_for_agent(number).await.map(Into::into) }),
    };
    Ok(Plan { needs: Vec::new(), act })
  }
}
