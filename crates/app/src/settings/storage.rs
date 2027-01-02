use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::storage::{Stands, Storage as Kept};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{section, setting, settings};

use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Dialog;
use crate::settings::choice::{refused, with_refusal};
use crate::settings::follows::{Followed, Follows, Goes};

pub struct Storage {
  desk: Desk,
  choosing: Errand,
  times_chosen: Ref<usize>,
  button: ElementRef,
  refusal: ElementRef,
}

impl Component for Storage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    if desk.known.storage().with_untracked(Option::is_some) {
      desk.known.tells(Ask::CountData);
    }
    Self {
      desk,
      choosing: Errand::default(),
      times_chosen: Ref::new(0),
      button: ElementRef::new(),
      refusal: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let Some(now) = self.desk.known.storage().get() else {
      return Element::from(Column::new());
    };
    let (desk, choosing, stands) = (self.desk.clone(), self.choosing.clone(), now.stands.clone());
    let times_chosen = self.times_chosen.clone();
    let presses = self.desk.keys.presses();
    let moves = quiet(&words.t("storage.general.move"))
      .id("move-data")
      .ref_element(self.button.clone())
      .loading(self.choosing.is_busy())
      .disabled(self.desk.known.is_away())
      .on_click(presses.once("move-data", move || match &stands {
        Stands::WhenDone { to } => desk.dialogs.open(Dialog::MoveDataWaits { to: to.clone() }),
        _ => {
          times_chosen.update(|times| *times += 1);
          chooses(&desk, &choosing);
        }
      }));
    let row = setting(&words.t("storage.general.name"), &says(&words, &now), moves);
    let refused = refused(&words, self.choosing.refused()).map(|why| {
      Column::new()
        .id("move-refused")
        .ref_element(self.refusal.clone())
        .describe("a11y_role", "alert")
        .child(why)
    });
    let follows = refused.is_some().then(|| {
      let followed = Followed {
        places: vec![self.button.clone(), self.refusal.clone()],
        goes: Goes::IntoView,
        times: self.times_chosen.get(),
      };
      Element::component_keyed::<Follows>("follows", followed)
    });
    let title = words.t("storage.general.title");
    Column::new()
      .child(with_refusal(section(&title, None, settings([row])), refused))
      .with_children(follows)
      .into()
  }
}

fn says(words: &Words, now: &Kept) -> std::sync::Arc<str> {
  let folder = written_out(&now.folder);
  match (&now.stands, now.size) {
    (Stands::WhenDone { to }, _) => words.t_args("storage.general.waits", [("folder", written_out(to))]),
    (_, Some(size)) => {
      let size = words.size(size);
      words.t_args("storage.general.says", [("size", &*size), ("folder", &*folder)])
    }
    (_, None) => words.t_args("storage.general.counting", [("folder", folder)]),
  }
}

fn chooses(desk: &Desk, choosing: &Errand) {
  let (asks, opens) = (desk.clone(), desk.dialogs.clone());
  let choose = async move {
    let Some(folder) = asks.outside.folder("", &asks.window).await else {
      return Ok(None);
    };
    let look = Ask::LookAtFolder(folder.to_string_lossy().into_owned());
    match asks.known.ask(look).await? {
      Reply::Target(target) => Ok(Some(target)),
      _ => Ok(None),
    }
  };
  choosing.run(desk, choose, move |target| {
    if let Some(target) = target {
      opens.open(Dialog::MoveData { target });
    }
  });
}
