use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::Row;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::ui::ButtonSize;

use super::strip;
use crate::controls::{plain, quiet, symbol};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::pane::in_one_line;
use crate::rows::cut;
use crate::theme::{Space, Type};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Download {
  Asks {
    file: Arc<str>,
    /// As it is said, "2.1 MB". Not every site tells it.
    size: Option<Arc<str>>,
    site: Arc<str>,
  },
  IsThere {
    file: Arc<str>,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saves {
  Save,
  NotNow,
  ShowInFolder,
}

#[derive(Clone)]
pub struct Saving {
  pub number: u64,
  pub download: Download,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(u64, Saves) + Send + Sync>,
}

impl PartialEq for Saving {
  fn eq(&self, other: &Self) -> bool {
    (self.number, &self.download) == (other.number, &other.download) && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Saving> for Element {
  fn from(saving: Saving) -> Self {
    Element::component_keyed::<Line>(format!("browser-download-{}", saving.number), saving)
  }
}

struct Line;

impl Component for Line {
  type Props = Saving;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Saving {
      number,
      download,
      on_press,
    } = ctx.props::<Saving>().clone();
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let id = |what: &str| format!("browser-{what}-{number}");
    let once = |what: &str, saves: Saves| {
      let on_press = on_press.clone();
      keys.presses().once(&id(what), move || on_press(number, saves))
    };
    let (file, says, buttons) = match &download {
      Download::Asks { file, size, site } => {
        let says = match size {
          Some(size) => words.t_args("browser.download.from", [("size", size), ("site", site)]),
          None => words.t_args("browser.download.from_unknown_size", [("site", site)]),
        };
        let not_now = plain(&words.t("browser.download.not_now"))
          .size(ButtonSize::Sm)
          .id(id("not-saved"))
          .on_click(once("not-saved", Saves::NotNow));
        let save = quiet(&words.t("browser.download.save"))
          .size(ButtonSize::Sm)
          .id(id("save"))
          .on_click(once("save", Saves::Save));
        (file, says, vec![not_now, save])
      }
      Download::IsThere { file } => {
        let show = quiet(&words.t("browser.download.show"))
          .size(ButtonSize::Sm)
          .id(id("show"))
          .on_click(once("show", Saves::ShowInFolder));
        (file, words.t("browser.download.is_there"), vec![show])
      }
    };
    let says = Row::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .child(cut(&in_one_line(file), Type::Name).name())
      .child(cut(&in_one_line(&says), Type::Label).detail());
    let buttons = Row::new()
      .flex_shrink(0.0)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .with_children(buttons);
    strip()
      .id(id("download"))
      .padding_left(Space::Lg)
      .child(symbol("download").size(IconSize::Sm))
      .child(says)
      .child(buttons)
  }
}
