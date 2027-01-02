use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::project::{Contents, Page};
use simpleharness_link::turn::Image;
use simpleharness_link::visible::written_out;
use simpleharness_ui::code::{self, Stands};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{Sum, nothing, pane};
use simpleharness_ui::picture::{self, OpenPicture};
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::{is_absolute, split_path};

use crate::desk::Desk;
use crate::place::Pane;
use crate::side::panes::{Following, Got, OnePaneProps};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
struct Read {
  path: Arc<str>,
  holds: Holds,
}

#[derive(Clone, PartialEq)]
enum Holds {
  Text { text: Arc<str>, missing: u64 },
  Picture(Image),
  Other { bytes: u64 },
}

fn read(reply: Reply) -> Option<Read> {
  let Reply::File(Page { path, contents }) = reply else {
    return None;
  };
  Some(Read {
    path: path.into(),
    holds: match contents {
      Contents::Text { text, missing } => Holds::Text {
        text: text.into(),
        missing,
      },
      Contents::Picture(image) => Holds::Picture(image),
      Contents::Other { bytes } => Holds::Other { bytes },
    },
  })
}

pub struct File {
  following: Following<Read>,
  on_beside: Arc<dyn Fn() + Send + Sync>,
}

impl Component for File {
  type Props = OnePaneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, props) = (Desk::of(ctx), ctx.props::<OnePaneProps>().clone());
    // A new chat can go to another project, and there the same path is another file.
    let works_in = props.chat.works_in_untracked().unwrap_or_default();
    let kept = props.provide_kept(ctx, &desk).within(&works_in);
    ctx.provide(kept.clone());
    let OnePaneProps { chat, pane } = props;
    let ask = {
      let (chat, pane) = (chat.clone(), pane.clone());
      move || match &pane {
        Pane::File { path } => Some(Ask::File {
          // The worktrees lie in the project, so from there each whole path of a file in one is found.
          project: match is_absolute(path) {
            true => chat.project.get_untracked()?,
            false => chat.works_in_untracked()?,
          },
          path: path.clone(),
        }),
        _ => None,
      }
    };
    let following = Following::begin(ctx, &desk, &kept, &chat, Some(pane), ask, read);
    ctx.on_effect({
      let (in_front, again) = (desk.places.in_front().clone(), following.again());
      let was_in_front = AtomicBool::new(true);
      move || {
        let is_in_front = in_front.get();
        let was_in_front = was_in_front.swap(is_in_front, Ordering::Relaxed);
        if is_in_front && !was_in_front {
          again();
        }
      }
    });
    Self {
      following,
      on_beside: Arc::new(|| {}),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePaneProps>().clone();
    let got = self.following.got.get();
    let path: Arc<str> = match (&got, &props.pane) {
      (Got::Is(read), _) => read.path.clone(),
      (_, Pane::File { path }) => path.as_str().into(),
      _ => Arc::default(),
    };
    let (name, folder) = split_path(&path);
    let pane = pane(Sum {
      note: Some(folder.into()),
      lines: None,
    });
    let words = Words::of(ctx);
    let holds = match got {
      Got::NotYet => return pane,
      Got::No(why) => return pane.empty(&words.told(&why)),
      Got::Is(read) => read.holds,
    };
    let label = written_out(&path);
    pane.below(match holds {
      Holds::Text { text, missing } => Element::from(code::File {
        id: "file-text".into(),
        label: label.into(),
        text,
        missing,
        stands: Stands::InPane,
      }),
      Holds::Picture(image) => {
        let picture = OpenPicture {
          id: "file-picture".into(),
          label: label.into_owned(),
          got: picture::Got::There(image),
          on_beside: self.on_beside.clone(),
        };
        let around = Column::new()
          .size(ALL, ALL)
          .padding_horizontal(Space::Md)
          .padding_vertical(Space::Sm);
        around.child(picture).into()
      }
      Holds::Other { bytes } => {
        let (name, size) = (written_out(name), words.size(bytes));
        nothing(&words.t_args("panes.cannot_be_shown", [("file", &*name), ("size", &*size)]))
      }
    })
  }
}
