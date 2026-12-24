use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use lurq::ui::MenuKeys;
use simpleharness_link::project::Named;
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::file_menu::{Names, file_menu};
use simpleharness_ui::menu::Handle;

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("file_menu", "File menu", draw);

const MOST: usize = 8;
/// Those with a slash at the end are folders.
const FILES: [&str; 12] = [
  "src/import/csv.rs",
  "tests/csv_rows.rs",
  "tests/csv-samples/",
  "tests/csv-samples/harbours.csv",
  "tests/csv-samples/north-harbours.csv",
  r"E:\shared\harbour-office\timetables\2026\winter\checked-by-hand\winter-2026.csv",
  "docs/two words.md",
  "src/",
  "src/main.rs",
  "README.md",
  "pictures/northwind-harbour-office-timetable-as-printed-for-winter-2026.png",
  "LICENSE",
];

fn draw(ctx: &mut Ctx) -> Element {
  let mut opens = |id: &'static str, letters: &'static str| ctx.mount_keyed::<Opens>(id, Shows { id, letters });
  let shown = component("file_menu::file_menu")
    .state("The best match first", opens("files-found", "csv"))
    .state("Before anything is typed", opens("files-first", ""))
    .state("A name that is too long", opens("files-long", "printed"))
    .state("Nothing fits", opens("files-nothing", "ferries.csv"));
  all([shown])
}

pub fn found(letters: &str) -> Names {
  let letters: Arc<str> = letters.into();
  let named = FILES.iter().map(|path| Named {
    path: path.trim_end_matches('/').to_owned(),
    is_folder: path.ends_with('/'),
  });
  let fits = |named: &Named| named.path.to_lowercase().contains(&*letters.to_lowercase());
  Names {
    files: named.filter(fits).take(MOST).collect(),
    letters,
    is_reading: false,
  }
}

#[derive(Clone, Copy, PartialEq)]
struct Shows {
  id: &'static str,
  letters: &'static str,
}

struct Opens {
  handle: Handle,
  keys: MenuKeys,
  on_choose: Arc<dyn Fn(&Named) + Send + Sync>,
}

impl Component for Opens {
  type Props = Shows;

  fn create(ctx: &mut Ctx) -> Self {
    let handle = Handle::new(ctx);
    Self {
      keys: MenuKeys::new(handle.button().clone()),
      handle,
      on_choose: Arc::new(|_| {}),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shows { id, letters } = *ctx.props::<Shows>();
    let button = self.handle.on(menu_button(&format!("@{letters}"))).id(id);
    let menu = file_menu(
      ctx,
      &format!("{id}-menu"),
      &self.handle,
      &self.keys,
      &found(letters),
      &self.on_choose,
    );
    Column::new().child(button.mount(ctx)).child(menu)
  }
}
