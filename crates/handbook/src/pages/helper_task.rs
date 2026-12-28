use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::helper_task::HelperTask;
use simpleharness_ui::theme::{Shade, Space};

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("helper_task", "Helpers", draw);

const GROUND: f32 = Space::Sm.px();
const PANE: f32 = 496.0 + 2.0 * GROUND;

pub(super) const TESTS: &str =
  "Add tests for read_rows: a file that ends with a newline, one that doesn’t, and one with only a header.";

const LONG: &str = "Look for every place that reads a time from a timetable, and make a table of them.

For each one say
- which formats it takes, such as 7:05, 07:05 and 0705,
- what it does with 24:00 and with an empty field, and
- whether a test holds that.

Do not change anything. The files are in src/import and src/search; the operators have importers of their own below \
src/import/operators, and north_harbours.rs reads two years at once. The times of the winter timetable are in \
timetables/2026-12-23/winter/departures-and-arrivals-of-all-harbours-with-the-extra-ferries-of-the-holidays.csv.

Answer with the table alone.";

const HEBREW: &str = "הוסף בדיקות לקובץ שמסתיים בשורה ריקה, ולקובץ שיש בו רק כותרת.";

fn draw(_: &mut Ctx) -> Element {
  let task = |from: &str, text: &str| HelperTask {
    from: from.into(),
    text: text.into(),
    is_later: false,
  };
  let later = HelperTask {
    is_later: true,
    ..task(
      "Claude Code",
      "A line with only spaces is no row. Skip it, and say so in a test.",
    )
  };
  all([component("helper_task::HelperTask")
    .on(Shade::Panel)
    .within(PANE, "In one paragraph", task("Claude Code", TESTS))
    .within(PANE, "A long one", task("Codex", LONG))
    .within(PANE, "From right to left", task("DeepSeek", HEBREW))
    .within(PANE, "What its agent writes while it works", later)])
}
