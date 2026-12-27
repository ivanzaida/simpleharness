use std::io;

use simpleharness_link::chat::Message;
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::wire::LONGEST_MESSAGE;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::refusal::{fault, refused};
use crate::event::FailureKind;
use crate::tools::{Image, picture};

pub async fn prepare(message: &mut Message, given_up: &CancellationToken) -> Result<(), Refusal> {
  message.images = fit(std::mem::take(&mut message.images), given_up).await?;
  // Count JSON escapes and the fitted pictures as Base64. The two quotes belong to the envelope.
  let mut room = Room(LONGEST_MESSAGE + 2);
  let too_long = |_| refused(told!("chat.message_too_long"));
  serde_json::to_writer(&mut room, &message.text).map_err(too_long)?;
  if let Some(command) = &message.command {
    serde_json::to_writer(&mut room, command).map_err(too_long)?;
  }
  if !message.images.is_empty() {
    serde_json::to_writer(&mut room, &message.images).map_err(too_long)?;
  }
  Ok(())
}

struct Room(usize);

impl io::Write for Room {
  fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
    self.0 = self.0.checked_sub(bytes.len()).ok_or(io::ErrorKind::FileTooLarge)?;
    Ok(bytes.len())
  }

  fn flush(&mut self) -> io::Result<()> {
    Ok(())
  }
}

/// In the chat a broken one would make every later request fail. If this is given up or dropped, it does not wait for
/// the picture that is being unpacked.
async fn fit(images: Vec<Image>, given_up: &CancellationToken) -> Result<Vec<Image>, Refusal> {
  let stop = given_up.child_token();
  let _guard = stop.clone().drop_guard();
  let all = images.len();
  let mut fitting = Vec::with_capacity(all);
  for (at, image) in images.into_iter().enumerate() {
    let stop = stop.clone();
    let seen = spawn_blocking(move || picture::see(&image.bytes, &stop));
    let seen = tokio::select! {
      biased;
      () = given_up.cancelled() => return Err(refused(told!("chat.message_stopped"))),
      seen = seen => seen,
    };
    match seen {
      Ok(Ok(seen)) => fitting.push(seen.image),
      Ok(Err(problem)) => {
        return Err(Refusal {
          kind: FailureKind::Picture(at),
          told: match all {
            1 => told!("chat.picture_not_sent", why = problem),
            _ => told!("chat.one_picture_not_sent", number = at + 1, all, why = problem),
          },
        });
      }
      Err(error) => {
        tracing::error!(%error, "looking at a picture broke");
        return Err(fault());
      }
    }
  }
  Ok(fitting)
}

#[cfg(test)]
mod tests {
  use std::io::Cursor;
  use std::time::Duration;

  use futures_util::poll;
  use image::{DynamicImage, ImageFormat};
  use tokio::time::timeout;

  use super::*;
  use crate::tools::picture::all_room;

  fn png(width: u32, height: u32) -> Image {
    let mut packed = Cursor::new(Vec::new());
    let blank = DynamicImage::new_luma8(width, height);
    blank.write_to(&mut packed, ImageFormat::Png).unwrap();
    Image {
      // The window goes by the name of a file, which can be wrong.
      media_type: "image/jpeg".into(),
      bytes: packed.into_inner().into(),
    }
  }

  fn none() -> Image {
    Image {
      media_type: "image/png".into(),
      bytes: b"this is no picture"[..].into(),
    }
  }

  async fn in_time<T>(what: impl Future<Output = T>) -> T {
    timeout(Duration::from_secs(60), what).await.expect("in time")
  }

  #[tokio::test]
  async fn room_takes_pictures_as_models_look_at_them() {
    let given_up = CancellationToken::new();
    assert_eq!(fit(Vec::new(), &given_up).await, Ok(Vec::new()));
    let small = png(30, 20);
    let taken = in_time(fit(vec![small.clone(), png(5152, 100)], &given_up))
      .await
      .unwrap();
    let [first, second] = &taken[..] else {
      panic!("{} pictures", taken.len())
    };
    assert_eq!((&*first.media_type, &first.bytes), ("image/png", &small.bytes));
    let second = image::load_from_memory(&second.bytes).unwrap();
    assert_eq!((second.width(), second.height()), (2576, 50));
  }

  #[tokio::test]
  async fn room_says_which_picture_it_cannot_take_and_why() {
    let given_up = CancellationToken::new();
    let small = || png(30, 20);
    for (images, which, said) in [
      (
        vec![none()],
        0,
        "The picture cannot be sent: it is broken, or neither PNG, JPEG, GIF nor WebP. Nothing of the message was taken. \
         Send it again without this picture, or with another copy of it.",
      ),
      (
        vec![small(), none(), small()],
        1,
        "Picture 2 of 3 cannot be sent: it is broken",
      ),
      (
        vec![small(), png(70_000, 1)],
        1,
        "Picture 2 of 2 cannot be sent: it has 70000 x 1 pixels, and no side may have more than 65535. Nothing",
      ),
    ] {
      let refusal = in_time(fit(images, &given_up)).await.unwrap_err();
      assert_eq!(refusal.kind, FailureKind::Picture(which));
      assert!(refusal.told.sentence.starts_with(said), "{refusal:?}");
    }
  }

  #[tokio::test]
  async fn room_does_not_wait_for_a_picture_that_was_given_up() {
    let room = in_time(all_room()).await;
    let given_up = CancellationToken::new();
    let mut fitting = Box::pin(fit(vec![png(30, 20)], &given_up));
    assert!(poll!(&mut fitting).is_pending());
    given_up.cancel();
    let refusal = in_time(fitting).await.unwrap_err();
    assert!(refusal.told.sentence.contains("was stopped"), "{refusal:?}");
    assert_eq!(refusal.kind, FailureKind::Other);
    drop(room);
  }
}
