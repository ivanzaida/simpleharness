use std::sync::{Arc, LazyLock};

use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::node::Element;
use simpleharness_link::turn::Image;
use simpleharness_ui::picture::{Attached, Controls, Got, OpenPicture, Picture, Whose};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("pictures", "Pictures", draw);

const ROOM: (f32, f32) = (640.0, 360.0);

static PAGE_AFTER: LazyLock<Image> = LazyLock::new(|| {
  let bytes = include_bytes!("../../../../designs/pictures/timetable-page-after.png");
  image("image/png", bytes)
});
static PRINTED: LazyLock<Image> = LazyLock::new(|| {
  let bytes = include_bytes!("../../../../designs/pictures/timetable-printed.jpg");
  image("image/jpeg", bytes)
});
static BROKEN: LazyLock<Image> = LazyLock::new(|| image("image/png", b"This is no picture"));

fn image(media_type: &str, bytes: &[u8]) -> Image {
  Image {
    media_type: media_type.to_owned(),
    bytes: bytes.into(),
  }
}

fn draw(_: &mut Ctx) -> Element {
  all([attached(), in_chat(), controls(), opened()])
}

fn attached() -> Shown {
  let of = |id: &str, image: &LazyLock<Image>, label: &str| Attached {
    id: id.into(),
    image: Image::clone(image),
    label: label.to_owned(),
    is_refused: false,
    is_being_prepared: false,
    on_open: Arc::new(|| {}),
    on_remove: Arc::new(|| {}),
  };
  component("picture::Attached")
    .state("Shown", of("attached-shown", &PAGE_AFTER, "1 of 3 · timetable.png"))
    .state(
      "The window cannot show it",
      of("attached-broken", &BROKEN, "2 of 3 · map.png"),
    )
    .state(
      "Refused",
      Attached {
        is_refused: true,
        ..of("attached-refused", &PRINTED, "3 of 3 · timetable.jpg")
      },
    )
    .state(
      "Being prepared",
      Attached {
        is_being_prepared: true,
        ..of("attached-prepared", &PRINTED, "1 of 1 · timetable.jpg")
      },
    )
}

fn in_chat() -> Shown {
  let of = |id: &str, whose, got| Picture {
    id: id.into(),
    label: "Picture 1 of 1".to_owned(),
    got,
    whose,
    on_open: Arc::new(|| {}),
  };
  let there = |image: &LazyLock<Image>| Got::There(Image::clone(image));
  component("picture::Picture")
    .state("Of a tool", of("picture-tool", Whose::Tool, there(&PAGE_AFTER)))
    .state("Yours", of("picture-yours", Whose::Yours, there(&PAGE_AFTER)))
    .state("Yours, upright", of("picture-upright", Whose::Yours, there(&PRINTED)))
    .state("Yours, on its way", of("picture-waits", Whose::Yours, Got::NotYet))
    .state(
      "Of a tool, on its way",
      of("picture-tool-waits", Whose::Tool, Got::NotYet),
    )
    .state("One that never came", of("picture-never", Whose::Yours, Got::Never))
}

fn controls() -> Shown {
  let of = |id: &str, at, of| Controls {
    id: id.into(),
    at,
    of,
    on_before: Arc::new(|| {}),
    on_after: Arc::new(|| {}),
    on_close: Arc::new(|| {}),
  };
  component("picture::Controls")
    .state("The last of two", of("controls", 2, 2))
    .state("The only one", of("controls-one", 1, 1))
}

fn opened() -> Shown {
  let of = |id: &str, got| {
    let open = OpenPicture {
      id: id.into(),
      label: "Picture 1 of 1".to_owned(),
      got,
      on_beside: Arc::new(|| {}),
    };
    Row::new().height(ROOM.1).child(open)
  };
  component("picture::OpenPicture")
    .within(
      ROOM.0,
      "Larger than its room; a click shows it in its own size",
      of("open-large", Got::There(PAGE_AFTER.clone())),
    )
    .within(ROOM.0, "On its way", of("open-waits", Got::NotYet))
}
