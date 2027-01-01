use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_ui::signals::{Watching, set};
use simpleharness_ui::under_box::SettingsRow;

use crate::support::Screen;

const SIZE: (u32, u32) = (600, 200);

#[derive(Clone)]
struct Told {
  sum: Signal<f32>,
  held: Arc<()>,
}

impl PartialEq for Told {
  fn eq(&self, other: &Self) -> bool {
    self.sum.id() == other.sum.id() && Arc::ptr_eq(&self.held, &other.held)
  }
}

struct Both {
  elements: [ElementRef; 2],
  _watching: Watching,
}

impl Component for Both {
  type Props = Told;

  fn create(ctx: &mut Ctx) -> Self {
    let elements = [ElementRef::new(), ElementRef::new()];
    let watching = Watching::default();
    watching.watches_only(&elements, {
      let (both, Told { sum, held }) = (elements.clone(), ctx.props::<Told>().clone());
      move || {
        let _held = &held;
        set(&sum, both.iter().map(ElementRef::height).sum());
      }
    });
    Self {
      elements,
      _watching: watching,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let high = |(element, high): (&ElementRef, f32)| Column::new().height(high).ref_element(element.clone());
    Column::new().with_children(self.elements.iter().zip([20.0, 40.0]).map(high))
  }
}

#[test]
fn watching_ends_with_the_component() {
  let (is_there, sum, held) = (Signal::new(true), Signal::new(0.0), Arc::new(()));
  let (shows, told) = (
    is_there.clone(),
    Told {
      sum: sum.clone(),
      held: held.clone(),
    },
  );
  let mut screen = Screen::of(SIZE, move |ctx| {
    let both = shows.get().then(|| ctx.mount_keyed::<Both>("both", told.clone()));
    Column::new().with_children(both).into()
  });
  screen.settle();
  assert_eq!(sum.get_untracked(), 60.0);
  assert!(Arc::strong_count(&held) > 2);
  is_there.set(false);
  screen.settle();
  assert_eq!(Arc::strong_count(&held), 2, "one here and one in what is shown");
}

#[test]
fn watching_keeps_no_row_that_is_gone() {
  let (is_there, id) = (Signal::new(true), Arc::<str>::from("row"));
  let (shows, own) = (is_there.clone(), id.clone());
  let mut screen = Screen::of(SIZE, move |_| {
    let row = shows.get().then(|| SettingsRow {
      id: own.clone(),
      project: "ferry-times".to_owned(),
      project_menu: None,
      computer: None,
      computers_menu: None,
      works: None,
      places_menu: None,
      account: None,
      account_trouble: None,
      account_menu: None,
      mode: Mode::Write,
      plans_first: false,
      mode_menu: None,
      tools_on: 45,
      tools_menu: None,
    });
    Column::new().with_children(row).into()
  });
  screen.settle();
  is_there.set(false);
  screen.settle();
  assert!(!screen.is_there("row"));
  assert_eq!(Arc::strong_count(&id), 2, "one here and one in what is shown");
}
