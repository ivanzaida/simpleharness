//! Images that servers give. A broken one in a chat would make every later request fail.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use image::{ImageFormat, Rgb, RgbImage};
use serde_json::{Value, json};
use simpleharness_core::tools::ToolAnswer;

use super::Chat;
use super::stand_in::{Script, Web, tool};
use crate::read_file::pictures::{noise, packed};
use crate::support::project::{refused, succeeds};

fn image(bytes: &[u8]) -> Value {
  json!({"type": "image", "mimeType": "image/png", "data": BASE64_STANDARD.encode(bytes)})
}

/// The answer to a call that shows these.
async fn shown(content: Vec<Value>, failed: bool) -> ToolAnswer {
  let web = Web::with(Script {
    tools: vec![tool("shows")],
    answers: [("shows".into(), json!({"content": content, "isError": failed}))].into(),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.ready("web").await;
  chat.call("web__shows", json!({})).await
}

#[tokio::test]
async fn servers_give_no_image_that_a_model_cannot_take() {
  let large = packed(RgbImage::from_pixel(5152, 100, Rgb([255, 0, 0])), ImageFormat::Png);
  let whole = packed(noise(50, 50), ImageFormat::Png);
  let photo = packed(noise(200, 200), ImageFormat::Jpeg);
  // A few bytes that claim 65,535 pixels each way: 17 GB.
  let huge = b"GIF89a\xff\xff\xff\xff\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
  let answer = shown(
    vec![
      image(&large),
      image(&whole[..whole.len() / 2]),
      image(huge),
      json!({"type": "text", "text": "And the photo:"}),
      image(&photo[..photo.len() / 2]),
    ],
    false,
  )
  .await;

  let images = answer.images.clone();
  let said = succeeds(answer);
  let said: Vec<_> = said.split("\n\n").collect();
  let [first, broken, too_large, text, last] = said[..] else {
    panic!("{said:?}");
  };
  assert!(
    first.starts_with("[Image 1: a PNG image of 5152 x 100 pixels, made smaller to 2576 x 50,"),
    "{first}"
  );
  let refusal = "[An image of the type `image/png` cannot be shown: it";
  assert!(broken.starts_with(&format!("{refusal} is broken (")), "{broken}");
  assert!(
    too_large.starts_with(&format!("{refusal} has 65535 x 65535 pixels, which is more than")),
    "{too_large}"
  );
  assert_eq!(text, "And the photo:");
  assert_eq!(last, "[Image 2: a JPEG image of 200 x 200 pixels]");

  let kinds: Vec<_> = images.iter().map(|image| &*image.media_type).collect();
  assert_eq!(kinds, ["image/png", "image/jpeg"]);
  let sizes = images
    .iter()
    .map(|image| image::load_from_memory(&image.bytes).unwrap());
  let sizes: Vec<_> = sizes.map(|image| (image.width(), image.height())).collect();
  assert_eq!(sizes, [(2576, 50), (200, 200)]);
  // It has an end now.
  assert!(images[1].bytes.ends_with(&[0xff, 0xd9]));
}

#[tokio::test]
async fn servers_give_no_more_images_than_an_answer_holds() {
  let small = image(&packed(noise(4, 4), ImageFormat::Png));
  let answer = shown(vec![small.clone(); 22], false).await;
  assert_eq!(answer.images.len(), 20);
  let said = succeeds(answer);
  assert_eq!(said.matches("[Image ").count(), 20, "{said}");
  let left_out = "[An image of the type `image/png` left out: one answer holds 20 images, or 8 MB of them]";
  assert_eq!(said.matches(left_out).count(), 2, "{said}");

  // An answer that says what went wrong has no images. It must not speak of one that is not there.
  let answer = shown(vec![json!({"type": "text", "text": "No such button."}), small], true).await;
  assert!(answer.images.is_empty());
  assert!(answer.text.starts_with("No such button."), "{}", answer.text);
  refused(answer, "The call has failed, so its images are not shown.");
}

#[tokio::test]
async fn servers_refuse_a_document_that_is_a_broken_image() {
  let whole = packed(noise(50, 50), ImageFormat::Png);
  let broken = BASE64_STANDARD.encode(&whole[..whole.len() / 2]);
  let web = Web::with(Script {
    documents: [(String::new(), json!({"resources": []}))].into(),
    contents: [("doc://map".into(), json!([{"uri": "doc://map", "blob": broken}]))].into(),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  chat.servers.set(vec![web.server("web")]);
  chat.ready("web").await;
  let answer = chat
    .call("read_mcp_resource", json!({"server": "web", "uri": "doc://map"}))
    .await;
  assert!(answer.images.is_empty());
  let said = succeeds(answer);
  assert!(
    said.starts_with("[The document `doc://map` cannot be shown: it is broken ("),
    "{said}"
  );
}
