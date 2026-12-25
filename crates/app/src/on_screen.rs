//! The runner starts this as a program of its own, for an agent also uses the PC while no window of ours is open.

pub mod crew;
pub mod desktop;
mod ears;
pub mod hand;
mod inbox;
mod lines;
pub mod opens;
pub mod order;
mod pane;
pub mod place;
pub mod scene;
mod stage;

use std::process::ExitCode;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::wgpu_render::WgpuRenderEngine;
use lurq::app::winit_shell::WinitWindow;
use lurq::app::{App, Tree};
use lurq::components::Row;
use lurq::node::Element;
use simpleharness_link::address::of_chat;
use simpleharness_link::chat::ChatId;
use simpleharness_ui::{i18n, theme};
use url::Url;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

use self::desktop::Desktop;
use self::stage::Outside;
use crate::start;

pub fn run() -> ExitCode {
  // lurq does the same, but only once it runs, and until then Windows would tell of other pixels.
  // SAFETY: it only changes how Windows counts for this program.
  unsafe {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
  }
  let mut app = App::new();
  theme::install(&mut app);
  theme::leave_unknown_symbols_empty();
  i18n::install(&app, &[]);
  i18n::fall_back_on_english(&app, |fault| tracing::warn!("{fault}"));
  let mut tree = Tree::new();
  tree.set_render_engine_factory(|| Box::new(WgpuRenderEngine::new()));
  tree.mount_root::<Nothing>(&mut app, ());

  let (says, said) = lines::speaker();
  let outside = Outside {
    says: Box::new(says),
    opens: Box::new(opens),
  };
  let inbox = stage::begin(app.clone(), tree.window().handle(), desktop(), outside);
  lines::speak(said, inbox.clone());
  lines::listen(inbox);
  // lurq ends with its first window, and this one is never shown.
  WinitWindow::new(app, tree)
    .with_title("simpleharness")
    .with_size(1, 1)
    .with_visible(false)
    .with_decorations(false)
    .with_skip_taskbar(true)
    .with_no_activate(true)
    .with_start_without_focus(true)
    .run();
  stage::end();
  ExitCode::SUCCESS
}

struct Nothing;

impl Component for Nothing {
  type Props = ();

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Row::new()
  }
}

fn opens(chat: ChatId) {
  let address = of_chat(chat);
  if start::is_driven() {
    // The name of the scheme leads to the app of the person, whoever drives this one.
    let outside = start::outside(true, &start::data(true));
    outside.show(&Url::parse(&address).expect("an address of ours is one"));
    return;
  }
  opens::by_explorer(address);
}

fn desktop() -> Desktop {
  #[cfg(feature = "driven")]
  if start::is_driven() {
    return Desktop::on(driven::monitors());
  }
  Desktop::default()
}

#[cfg(feature = "driven")]
mod driven {
  use std::env;

  use serde::Deserialize;

  use super::desktop::scale_near;
  use super::place::{Area, Monitor};

  #[derive(Deserialize)]
  struct MadeUp {
    whole: [i32; 4],
    work: [i32; 4],
  }

  /// A test names some that lie past the real ones, so that nothing is shown to the person.
  pub fn monitors() -> Option<Vec<Monitor>> {
    let said = env::var("SIMPLEHARNESS_MONITORS").ok()?;
    let made_up: Vec<MadeUp> = serde_json::from_str(&said).expect("the test writes them as JSON");
    let area = |[left, top, right, bottom]: [i32; 4]| Area {
      left,
      top,
      right,
      bottom,
    };
    let monitors = (1..).zip(made_up).map(|(id, made_up)| Monitor {
      id,
      whole: area(made_up.whole),
      work: area(made_up.work),
      // Windows and lurq go by the real one that is nearest.
      scale: scale_near(area(made_up.whole)),
    });
    Some(monitors.collect())
  }
}
