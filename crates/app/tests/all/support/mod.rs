#![allow(dead_code)]

pub mod conversation;
pub mod helping;
pub mod keeper;
pub mod later;
pub mod runner;
pub mod scene;
pub mod screen;
pub mod settings;
pub mod stage;
pub mod terminals;
pub mod usage;
pub mod web;
pub mod window;
pub mod worktrees;
pub mod world;

use std::sync::LazyLock;

use lurq::app::App;
use simpleharness::start::TEXTS;
use simpleharness_ui::i18n::{self, Words};

pub fn words() -> &'static Words {
  static WORDS: LazyLock<Words> = LazyLock::new(|| {
    let app = App::new();
    i18n::install(&app, &[TEXTS]);
    Words::of_app(&app)
  });
  &WORDS
}
