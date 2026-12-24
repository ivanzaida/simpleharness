use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lurq::app::Tree;
use lurq::app::window::WindowHandle;

/// Only the shell of lurq knows what was asked of a window, so without one it can only be counted.
pub struct Window {
  tree: Tree,
  asked: Arc<AtomicUsize>,
}

impl Window {
  pub fn new() -> Self {
    let (tree, asked) = (Tree::new(), Arc::new(AtomicUsize::new(0)));
    tree.set_canvas_waker({
      let asked = asked.clone();
      move || {
        asked.fetch_add(1, Ordering::Relaxed);
      }
    });
    Self { tree, asked }
  }

  pub fn handle(&self) -> WindowHandle {
    self.tree.window().handle()
  }

  pub fn asked(&self) -> usize {
    self.asked.swap(0, Ordering::Relaxed)
  }
}
