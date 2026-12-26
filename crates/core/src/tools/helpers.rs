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
}

/// Weak, as [`Delegate`](super::delegate::Delegate) is.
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
    let Arguments { stop } = arguments(call.arguments)?;
    let helpers = self.0.upgrade().ok_or("This conversation is closed.")?;
    let act = match stop {
      None => Act::look(move |_| Ok(helpers.told_all().into())),
      Some(number) => Act::run(async move { helpers.stop_for_agent(number).await.map(Into::into) }),
    };
    Ok(Plan { needs: Vec::new(), act })
  }
}
