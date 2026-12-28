use std::cell::RefCell;
use std::sync::{Arc, LazyLock};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::images::{ImageSizeCap, ImageSource, decode_image};
use lurq::node::Element;
use simpleharness_link::turn::Image;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::dialogs::{Dialogs, Opened, Own};
use simpleharness_ui::picture::{
  Attached, Controls, Got, Large, MorePictures, OpenPicture, Picture, Small, SmallPicture, Whose, Why, over,
};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("pictures", "Pictures", draw);

const ROOM: (f32, f32) = (640.0, 360.0);

pub static PAGE_AFTER: LazyLock<Image> = LazyLock::new(|| {
  let bytes = include_bytes!("../../../../designs/pictures/timetable-page-after.png");
  image("image/png", bytes)
});
pub static PRINTED: LazyLock<Image> = LazyLock::new(|| {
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

fn draw(ctx: &mut Ctx) -> Element {
  let dialogs = Dialogs::of(ctx);
  all([
    attached(&dialogs),
    in_chat(&dialogs),
    in_a_line(&dialogs),
    more(&dialogs),
    controls(),
    opened(),
    over_the_window(&dialogs),
  ])
}

fn large(label: &str, got: Got) -> Large {
  Large {
    label: label.to_owned(),
    got,
  }
}

pub fn there(image: &LazyLock<Image>) -> Got {
  Got::There(Image::clone(image))
}

fn attached(dialogs: &Dialogs<Own>) -> Shown {
  let of = |id: &str, image: &LazyLock<Image>, label: &str| Attached {
    id: id.into(),
    image: Image::clone(image),
    label: label.to_owned(),
    is_refused: false,
    is_being_prepared: false,
    on_open: Arc::new(|| {}),
    on_remove: Arc::new(|| {}),
  };
  let mut message = [
    of("attached-shown", &PAGE_AFTER, "1 of 3 · timetable.png"),
    of("attached-broken", &BROKEN, "2 of 3 · map.png"),
    of("attached-refused", &PRINTED, "3 of 3 · timetable.jpg"),
  ];
  let all = all_large(&message);
  for (at, attached) in message.iter_mut().enumerate() {
    attached.on_open = opens(dialogs, &all, at);
  }
  let [shown, broken, refused] = message;
  component("picture::Attached")
    .state("Shown", shown)
    .state("The window cannot show it", broken)
    .state(
      "Refused",
      Attached {
        is_refused: true,
        ..refused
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

fn in_chat(dialogs: &Dialogs<Own>) -> Shown {
  let of = |id: &str, whose, message: &Arc<[Large]>, at: usize| Picture {
    id: id.into(),
    label: message[at].label.clone(),
    got: message[at].got.clone(),
    whose,
    on_open: opens(dialogs, message, at),
  };
  let tool = [large("1 of 1 · timetable.png", there(&PAGE_AFTER))].into();
  let waits = [large("1 of 1", Got::NotYet)].into();
  let yours = [
    large("1 of 4 · timetable.png", there(&PAGE_AFTER)),
    large("2 of 4 · timetable.jpg", there(&PRINTED)),
    large("3 of 4", Got::NotYet),
    large("4 of 4", Got::Never),
  ]
  .into();
  component("picture::Picture")
    .state("Of a tool", of("picture-tool", Whose::Tool, &tool, 0))
    .state("Yours", of("picture-yours", Whose::Yours, &yours, 0))
    .state("Yours, upright", of("picture-upright", Whose::Yours, &yours, 1))
    .state("Yours, on its way", of("picture-waits", Whose::Yours, &yours, 2))
    .state(
      "Of a tool, on its way",
      of("picture-tool-waits", Whose::Tool, &waits, 0),
    )
    .state("One that never came", of("picture-never", Whose::Yours, &yours, 3))
}

pub fn small(id: &str, image: &LazyLock<Image>, label: &str, on_open: Arc<dyn Fn() + Send + Sync>) -> SmallPicture {
  let source = ImageSource::Bytes(image.bytes.clone());
  let pixels = decode_image(&source, Some(ImageSizeCap::new(224, 224))).expect("it is a picture");
  SmallPicture {
    id: id.into(),
    label: label.to_owned(),
    small: Small::There(pixels),
    on_open,
  }
}

fn in_a_line(dialogs: &Dialogs<Own>) -> Shown {
  let all: Arc<[Large]> = [
    large("Picture 1 of 4, timetable.png", there(&PAGE_AFTER)),
    large("Picture 2 of 4, timetable.jpg", there(&PRINTED)),
    large("Picture 3 of 4", Got::NotYet),
    large("Picture 4 of 4, map.png", there(&BROKEN)),
  ]
  .into();
  let of = |id: &str, image, at: usize| small(id, image, &all[at].label, opens(dialogs, &all, at));
  let without = |id: &str, at: usize, small| SmallPicture {
    small,
    ..of(id, &PAGE_AFTER, at)
  };
  component("picture::SmallPicture")
    .state("Shown", of("small-shown", &PAGE_AFTER, 0))
    .state("Upright", of("small-upright", &PRINTED, 1))
    .state("On its way", without("small-waits", 2, Small::NotYet))
    .state("Cannot be shown", without("small-never", 3, Small::Never(Why::Broken)))
}

fn more(dialogs: &Dialogs<Own>) -> Shown {
  let all = [
    large("1 of 2 · timetable.png", there(&PAGE_AFTER)),
    large("2 of 2 · timetable.jpg", there(&PRINTED)),
  ]
  .into();
  let of = |id: &str, many| MorePictures {
    id: id.into(),
    many,
    on_open: opens(dialogs, &all, 0),
  };
  component("picture::MorePictures")
    .state("A few", of("small-more", 2))
    .state("Many", of("small-many", 128))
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

fn over_the_window(dialogs: &Dialogs<Own>) -> Shown {
  let page = || there(&PAGE_AFTER);
  let press = |id: &str, says: &str, pictures: Vec<Large>, at| {
    let open = opens(dialogs, &pictures.into(), at);
    quiet(says).id(id).on_click(move |_| open())
  };
  let two = vec![
    large("1 of 2 · timetable.png", page()),
    large("2 of 2 · timetable.jpg", there(&PRINTED)),
  ];
  let missing = vec![
    large("1 of 3", Got::NotYet),
    large("2 of 3", Got::Never),
    large("3 of 3 · map.png", there(&BROKEN)),
  ];
  component("picture::over")
    .state("The last of two", press("over-two", "Open the last of two", two, 1))
    .state(
      "The only one",
      press(
        "over-one",
        "Open the only one",
        vec![large("1 of 1 · timetable.png", page())],
        0,
      ),
    )
    .state(
      "On its way, never came, cannot be shown",
      press("over-missing", "Open what is not there", missing, 0),
    )
}

pub fn all_large(attached: &[Attached]) -> Arc<[Large]> {
  let large = |attached: &Attached| large(&attached.label, Got::There(attached.image.clone()));
  attached.iter().map(large).collect()
}

pub fn opens(dialogs: &Dialogs<Own>, pictures: &Arc<[Large]>, at: usize) -> Arc<dyn Fn() + Send + Sync> {
  let (dialogs, pictures) = (dialogs.clone(), pictures.clone());
  Arc::new(move || open(&dialogs, pictures.clone(), at))
}

pub fn open(dialogs: &Dialogs<Own>, pictures: Arc<[Large]>, at: usize) {
  OPENED.set((pictures, at));
  dialogs.open(OVER);
}

const OVER: Own = Own {
  name: "picture",
  draws: |ctx, opened| ctx.mount_keyed::<Over>(&opened.number().to_string(), opened),
};

thread_local! {
  /// `Own` draws with a bare function, which can hold no pictures.
  static OPENED: RefCell<(Arc<[Large]>, usize)> = RefCell::default();
}

struct Over {
  pictures: Arc<[Large]>,
  first: usize,
  on_shown: Arc<dyn Fn(usize) + Send + Sync>,
}

impl Component for Over {
  type Props = Opened<Own>;

  fn create(_: &mut Ctx) -> Self {
    let (pictures, first) = OPENED.with_borrow(Clone::clone);
    Self {
      pictures,
      first,
      on_shown: Arc::new(|_| {}),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened<Own>>();
    over(opened, self.pictures.clone(), self.first, self.on_shown.clone())
  }
}
