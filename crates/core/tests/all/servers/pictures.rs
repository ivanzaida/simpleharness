//! Images that servers give. A broken one in a chat would make every later request fail.

use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use image::{ImageFormat, Rgb, RgbImage};
use serde_json::{Value, json};
use simpleharness_core::tools::ToolAnswer;
use tokio::time::Instant;

use super::Chat;
use super::stand_in::{Script, Web, tool};
use crate::read_file::pictures::{noise, packed};
use crate::support::project::{refused, succeeds};

fn image(bytes: &[u8]) -> Value {
  json!({"type": "image", "mimeType": "image/png", "data": BASE64_STANDARD.encode(bytes)})
}

/// The beginning of a JPEG in several passes that claims 2,500 pixels each way. In a build for tests it takes a second or more
/// to unpack. A larger one would keep the images of other tests waiting.
fn slow() -> Vec<u8> {
  let mut jpeg = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
  jpeg.extend([1; 64]);
  jpeg.extend([
    0xff, 0xc2, 0, 17, 8, 0x09, 0xc4, 0x09, 0xc4, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0,
  ]);
  jpeg.extend([0xff, 0xc4, 0, 20, 0, 1]);
  jpeg.extend([0; 16]);
  jpeg.extend([0xff, 0xda, 0, 12, 3, 1, 0, 2, 0, 3, 0, 0, 0, 0]);
  jpeg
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
    too_large.starts_with(&format!("{refusal} has 65535 x 65535 pixels, and to unpack it takes")),
    "{too_large}"
  );
  assert_eq!(text, "And the photo:");
  assert_eq!(
    last,
    "[Image 2: a JPEG image of 200 x 200 pixels; its data breaks off, so parts of it may be grey or blurred]"
  );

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
  let left_out = "[An image of the type `image/png` left out: of one answer 20 images are looked at, and 8 MB of them";
  assert_eq!(said.matches(left_out).count(), 2, "{said}");

  // An answer that says what went wrong has no images. It must not speak of one that is not there.
  let answer = shown(vec![json!({"type": "text", "text": "No such button."}), small], true).await;
  assert!(answer.images.is_empty());
  assert!(answer.text.starts_with("No such button."), "{}", answer.text);
  refused(answer, "The call has failed, so its images are not shown.");
}

/// All 20 of them would take several times as long as the call may.
#[tokio::test]
async fn servers_have_their_time_for_unpacking_images_too() {
  let text = |text: &str| json!({"type": "text", "text": text});
  let mut content = vec![text("The first word.")];
  content.extend(vec![image(&slow()); 20]);
  content.push(text("The last word."));
  let web = Web::with(Script {
    tools: vec![tool("shows"), tool("says")],
    answers: [
      ("shows".into(), json!({"content": content})),
      ("says".into(), json!({"content": [text("Still here.")]})),
    ]
    .into(),
    ..Script::default()
  })
  .await;
  let chat = Chat::new();
  let mut server = web.server("web");
  let limit = Duration::from_secs(3);
  server.timeout = limit;
  chat.servers.set(vec![server]);
  chat.ready("web").await;
  let began = Instant::now();
  let said = succeeds(chat.call("web__shows", json!({})).await);
  let took = began.elapsed();
  assert!(took < limit + Duration::from_secs(5), "{took:?}");
  assert!(
    said.starts_with("The first word.\n\n[") && said.ends_with("]\n\nThe last word."),
    "{said}"
  );
  let missing = "[An image of the type `image/png` is missing: the server has done what it was asked,";
  assert!(said.matches(missing).count() > 1, "{said}");
  succeeds(chat.call("web__says", json!({})).await);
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
