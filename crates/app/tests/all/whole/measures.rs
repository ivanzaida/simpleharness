use std::time::{Duration, Instant};

use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::GetCurrentProcess;

use super::computer::Computer;
use super::hands::Hands;
use super::window::Window;

const FRAMES: usize = 400;
const STEP: f32 = 120.0;

fn memory() -> usize {
  let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
  let mut counters = PROCESS_MEMORY_COUNTERS::default();
  // SAFETY: there is room for as much as `size` says.
  let is_said = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
  assert!(is_said.as_bool());
  counters.PagefileUsage >> 20
}

/// Without a graphics card: a frame is all that is done until it could be handed to one.
#[test]
#[ignore = "measures the window as the tests are built, also with `test --release`, and wants a computer that does nothing else"]
fn measures_of_the_start_and_of_a_long_chat() {
  let computer = Computer::with_the_project();
  let began = Instant::now();
  let mut window = Window::open(&computer, Hands::Mouse);
  window.awaits_id("message-text");
  println!(
    "until a message can be written, with the start of the runner: {:?}",
    began.elapsed()
  );
  let before = memory();
  window.says("much");
  window.awaits_the_end();
  println!("memory: {before} MB, with the long chat {} MB", memory());

  window.hold_still();
  let end = window.texts();
  let mut frames: Vec<Duration> = (0..FRAMES)
    .map(|number| {
      let down = if number < FRAMES / 2 { -STEP } else { STEP };
      let began = Instant::now();
      window.scroll("lines", down);
      let took = began.elapsed();
      if number == FRAMES / 2 {
        assert_ne!(window.texts(), end, "nothing was scrolled");
      }
      took
    })
    .collect();
  frames.sort_unstable();
  let at = |share: usize| frames[(FRAMES - 1) * share / 100];
  println!(
    "a frame while one scrolls: half take {:?}, 95 of 100 take {:?}, the longest {:?}",
    at(50),
    at(95),
    at(100)
  );
}
