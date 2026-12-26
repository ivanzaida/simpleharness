//! Programs that are only made up, for the tool `computer`: no window of the person is looked at or touched.

use std::cell::Cell;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

use image::{ImageFormat, Rgb, RgbImage};
use simpleharness_core::hands::script::Scripts;
use simpleharness_core::hands::{App, Offer, Program, serve_with};
use simpleharness_core::tools::Image;

use super::made_up::{MadeUp, button, control, field};

pub const PARCELS: &str = "Parcel List";
pub const EXPLORER: &str = "Explorer";
pub const LABELS: &str = "Parcel Label Printer";
pub const COMMAND_PROMPT: &str = "Command Prompt";

/// Long enough to see in the window that it is at work, and to stop it.
const TAKES: Duration = Duration::from_secs(3);
const ROW: u32 = 30;
const ROWS: u32 = 7;
const WIDTH: u32 = 400;

pub fn hands() -> ! {
  serve_with(|| {
    let is_paid = Rc::new(Cell::new(false));
    let mut scripts = Scripts::new(Box::new(world(&is_paid)));
    Box::new(move |run, call| {
      let mut end = scripts.run(run, call);
      for picture in &mut end.pictures {
        *picture = drawn(is_paid.get());
      }
      end
    })
  })
}

fn world(is_paid: &Rc<Cell<bool>>) -> MadeUp {
  let world = MadeUp::new();
  let app = |name: &str, file: &str, signer: Option<&str>| {
    let app = App {
      name: name.into(),
      program: Program::File(file.into()),
      signer: signer.map(Into::into),
    };
    world.has_app(app.clone());
    app
  };
  let parcels = app(
    PARCELS,
    r"C:\Program Files\Parcels\parcel-list.exe",
    Some("North Harbours Software"),
  );
  let explorer = app(EXPLORER, r"C:\Windows\explorer.exe", Some("Microsoft Corporation"));
  let labels = app(LABELS, r"C:\Tools\labels\label-printer.exe", None);
  app(
    COMMAND_PROMPT,
    r"C:\Windows\System32\cmd.exe",
    Some("Microsoft Corporation"),
  );

  let row = |text: &str| control("list item", text, None, Offer::Choose);
  let window = world.window(
    &parcels,
    "Parcels",
    [
      row("4713 paid"),
      row("4714 open"),
      row("4715 paid"),
      button("Mark 4714 as paid"),
    ],
  );
  world.needs_input(&parcels);
  let is_paid = is_paid.clone();
  world.when_pressed("Mark 4714 as paid", move |world| {
    sleep(TAKES);
    if !is_paid.replace(true) {
      world.renames(&window, "4714 open", "4714 paid");
    }
  });
  world.window(
    &explorer,
    "Documents",
    [row("Invoices"), row("Letters"), row("timetable.csv")],
  );
  world.window(&labels, "Labels", [field("To", ""), button("Print")]);
  world
}

fn drawn(is_paid: bool) -> Image {
  const PAPER: Rgb<u8> = Rgb([252, 252, 249]);
  const LINE: Rgb<u8> = Rgb([214, 214, 208]);
  const HEAD: Rgb<u8> = Rgb([232, 232, 226]);
  const CHOSEN: Rgb<u8> = Rgb([198, 220, 245]);
  const INK: Rgb<u8> = Rgb([90, 90, 86]);
  let picture = RgbImage::from_fn(WIDTH, ROW * ROWS, |x, y| {
    let (row, inside) = (y / ROW, y % ROW);
    let is_a_word = (11..19).contains(&inside);
    let is_paid = row != 2 || is_paid;
    match x {
      _ if inside == ROW - 1 => LINE,
      16..60 | 120..230 if is_a_word => INK,
      310..350 if is_a_word && (row == 0 || is_paid) => INK,
      _ if row == 0 => HEAD,
      _ if row == 2 => CHOSEN,
      _ => PAPER,
    }
  });
  let mut packed = Cursor::new(Vec::new());
  picture
    .write_to(&mut packed, ImageFormat::Png)
    .expect("a small picture fits into the memory");
  Image {
    media_type: "image/png".into(),
    bytes: Arc::from(packed.into_inner()),
  }
}
