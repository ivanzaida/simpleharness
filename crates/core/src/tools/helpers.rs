use std::sync::Weak;

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::helpers::Helpers;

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
    ToolDefinition {
      name: NAME.into(),
      description:
        "Lists the helpers of this chat: which of them work, wait or are done. Or stops one of them. When one is done \
                    you are told anyway, so do not ask again and again."
          .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "models": {"type":"string", "description":"List this agent's account names and model ids with efforts."},
          "account": {"type":"string", "description":"With models, the exact account name or listed alias. Defaults to the first."},
          "offset": {"type":"integer", "minimum":0, "description":"Skip this many models."},
          "stop": {
            "type": "integer",
            "minimum": 1,
            "description": "The number of the helper to stop, with the commands that it has started. What it has done so far stays.",
          },
        },
        "additionalProperties": false,
      }),
    }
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
      (None, None, None) => Act::look(move |_| Ok(helpers.told_all().into())),
      (Some(_), _, Some(_)) => return Err("Give `models` with `offset`, without `stop`.".into()),
      (Some(_), Some(_), _) => return Err("Give either `models` or `stop`.".into()),
      (None, None, Some(_)) => return Err("Give `models` with `offset`.".into()),
      (Some(number), None, _) => Act::run(async move { helpers.stop_for_agent(number).await.map(Into::into) }),
    };
    Ok(Plan { needs: Vec::new(), act })
  }
}
