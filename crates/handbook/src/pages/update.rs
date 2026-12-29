use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::update::{Changed, Release};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::dialog::{NARROW, WIDTH};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::update::{notes, versions};

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("update", "Updates", draw);

const DAY: u64 = 24 * 60 * 60 * 1000;

const PLAIN: &str = "Steps between two answers are one line, which opens on a click.\n\nAn agent that thinks says so, and \
                     shows its thoughts if it tells them.\n\nLinks in your own messages open.";
const STEPS: &str = "## New\n\n- Steps between two answers are one line, which opens on a click.\n\n## Fixed\n\n- “Open \
                     folder” opens the folder in front of the window.";
const SEARCH: &str = "## Better\n\n- A chat of 500 steps scrolls without a stutter.\n- Search in a chat opens the line \
                      that holds what it found.";
const MONITOR: &str = "## Fixed\n\n- The window comes back on the right monitor after a restart, also if one of them was \
                       taken away meanwhile and another one stands in its place.\n- An account that was signed out is \
                       found again at once.";
const FROM_A_STRANGER: &str = "A [link](https://harbour.example) and ![a picture](https://harbour.example/ferry.png) are \
                               only their words.\n\n<b>A tag</b> is what is written.\n\n- One\n  - within another";

fn draw(ctx: &mut Ctx) -> Element {
  all([
    component("update::notes")
      .within(NARROW, "Paragraphs", notes(PLAIN))
      .within(NARROW, "Headings and points", notes(STEPS))
      .within(NARROW, "What does nothing here", notes(FROM_A_STRANGER)),
    changes(ctx),
  ])
}

fn changes(ctx: &mut Ctx) -> Shown {
  let mut shows = |id: &'static str, releases: &'static [Said], is_cut| {
    let changes = Changes { releases, is_cut };
    ctx.mount_keyed::<Versions>(id, changes)
  };
  component("update::versions")
    .within(WIDTH, "Several", shows("versions-several", &SEVERAL, false))
    .within(NARROW, "Only one", shows("versions-one", &SEVERAL[..1], false))
    .within(
      WIDTH,
      "Older ones are not known",
      shows("versions-cut", &SEVERAL[1..2], true),
    )
    .within(
      NARROW,
      "Nobody has written anything",
      shows("versions-empty", &[("1.0.4", 0, "")], false),
    )
}

type Said = (&'static str, u64, &'static str);

static SEVERAL: [Said; 3] = [("1.0.3", 3, STEPS), ("1.0.2", 9, SEARCH), ("1.0.1", 400, MONITOR)];

#[derive(Clone, PartialEq)]
struct Changes {
  releases: &'static [Said],
  is_cut: bool,
}

struct Versions {
  clock: Clock,
}

impl Component for Versions {
  type Props = Changes;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Changes { releases, is_cut } = ctx.props::<Changes>().clone();
    let now = self.clock.now();
    let releases = releases.iter().map(|(version, days, notes)| Release {
      version: (*version).to_owned(),
      published: Some(now.saturating_sub(days * DAY)),
      notes: (*notes).to_owned(),
    });
    let changed = Changed {
      from: "1.0.0".to_owned(),
      to: "1.0.3".to_owned(),
      releases: releases.collect(),
      is_cut,
      is_seen: true,
    };
    versions(&Words::of(ctx), &changed, now, &self.clock.zone())
  }
}
