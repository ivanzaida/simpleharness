use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_ui::copy::copy;
use simpleharness_ui::theme::Shade;

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("replies", "Replies", draw);

fn draw(_: &mut Ctx) -> Element {
  let command = "cargo test --test csv_rows";
  all([component("copy::copy").on(Shade::Frame).state(
    "Says so for two seconds once pressed",
    copy("copy-command", command.into()),
  )])
}
