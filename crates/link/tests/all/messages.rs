//! What is sent arrives as it was.

use serde_json::json;
use simpleharness_link::turn::{Image, Step, ToolAnswer};

#[test]
fn message_with_an_image_is_text_and_arrives_whole() {
  let image = Image {
    media_type: "image/png".into(),
    bytes: [0, 159, 146, 150, 255].as_slice().into(),
  };
  let step = Step::ToolResult {
    id: "1".into(),
    answer: ToolAnswer {
      images: vec![image],
      ..ToolAnswer::ok("a picture")
    },
  };
  let sent = serde_json::to_value(&step).unwrap();
  let images = json!([{"media_type": "image/png", "bytes": "AJ+Slv8="}]);
  assert_eq!(sent["tool_result"]["answer"]["images"], images);
  assert_eq!(serde_json::from_value::<Step>(sent).unwrap(), step);
}

#[test]
fn message_without_newer_fields_is_still_read() {
  let old = json!({"tool_result": {"id": "1", "answer": {"text": "ok", "failed": false}}});
  let step = Step::ToolResult {
    id: "1".into(),
    answer: ToolAnswer::ok("ok"),
  };
  assert_eq!(serde_json::from_value::<Step>(old).unwrap(), step);
}
