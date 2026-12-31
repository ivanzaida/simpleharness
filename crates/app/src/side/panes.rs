mod following;
mod works;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::components::Column;
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::changes::Lines;
use simpleharness_ui::pane::{Heading, Pin, Press};
use simpleharness_ui::theme::Space;

pub use self::following::{Following, Got};
use self::works::Works;
use crate::desk::Desk;
use crate::frame::room::focus::way_in;
use crate::frame::room::{Layout, Part};
use crate::known::OpenChat;
use crate::place::{OpenPane, Pane};
use crate::side::browser::Browser;
use crate::side::changes::{Changes, Proposed};
use crate::side::file::File;

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
pub struct PanesProps {
  pub chat: OpenChat,
}

pub struct Panes {
  desk: Desk,
  layout: Option<Layout>,
  focus: FocusHandle,
  stood: Ref<Vec<Standing>>,
}

#[derive(Clone)]
struct Standing {
  pane: Pane,
  place: ElementRef,
  way_in: ElementRef,
}

impl Standing {
  /// Another file or another helper is chosen within the pane, while each change to be allowed has one of its own.
  fn is_still(&self, pane: &Pane) -> bool {
    match pane {
      Pane::Proposed { .. } => self.pane == *pane,
      _ => self.pane.is_like(pane),
    }
  }
}

impl Component for Panes {
  type Props = PanesProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      layout: ctx.use_context::<Layout>(),
      focus: ctx.focus_handle(),
      stood: Ref::new(Vec::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<PanesProps>().chat.clone();
    let side = &self.desk.side;
    let (panes, is_large, led) = (side.panes().get(), side.large().get(), side.led().get());
    let stand = self.stand(&panes);
    if let Some(next) = self.takes_a_place_with_the_focus(&stand) {
      ctx.focus(&next.way_in);
    }
    self.stood.set(stand.clone());
    let panes = panes.iter().zip(stand).map(
      |(
        open,
        Standing {
          place, way_in: into, ..
        },
      )| {
        let props = OnePaneProps {
          chat: chat.clone(),
          open: open.clone(),
          is_large,
        };
        let pane = match &open.pane {
          Pane::Changes { .. } => ctx.mount_keyed::<Changes>("changes", props),
          Pane::Proposed { question } => {
            // Questions of two chats can have the same number.
            let key = format!("proposed-{}-{question}", chat.identity);
            ctx.mount_keyed::<Proposed>(&key, props)
          }
          Pane::File { path } => {
            let folder = chat.works_in().unwrap_or_default();
            ctx.mount_keyed::<File>(&format!("file-{path}-of-{folder}"), props)
          }
          Pane::Helpers { .. } => ctx.mount_keyed::<Works>("helpers", props),
          Pane::Tasks { .. } => ctx.mount_keyed::<Works>("tasks", props),
          Pane::Browser => ctx.mount_keyed::<Browser>("browser", props),
        };
        let is_led_into = led.as_ref().is_some_and(|led| led.into.is_like(&open.pane));
        Column::new()
          .key(named(&open.pane))
          .ref_element(place)
          .width(ALL)
          .flex(1.0)
          .min_height(0.0)
          .with_children(is_led_into.then(|| way_in(side.way_in(), &self.focus)))
          .child(way_in(&into, &self.focus))
          .child(pane)
      },
    );
    // In a row it takes only its share, and leaves the rest to the chat.
    Column::new()
      .size(ALL, ALL)
      .flex(1.0)
      .min_width(0.0)
      .spacing(Space::Sm)
      .with_children(panes.collect::<Vec<_>>())
  }
}

impl Panes {
  fn stand(&self, panes: &[OpenPane]) -> Vec<Standing> {
    let stood = self.stood.get();
    let stand = panes.iter().map(|OpenPane { pane, .. }| {
      let before = stood.iter().find(|before| before.is_still(pane));
      let [place, way_in] = match before {
        Some(before) => [&before.place, &before.way_in].map(ElementRef::clone),
        None => std::array::from_fn(|_| ElementRef::new()),
      };
      Standing {
        pane: pane.clone(),
        place,
        way_in,
      }
    });
    stand.collect()
  }

  fn takes_a_place_with_the_focus<'s>(&self, stand: &'s [Standing]) -> Option<&'s Standing> {
    let stood = self.stood.get();
    let mut gone = stood
      .iter()
      .filter(|before| !stand.iter().any(|now| before.is_still(&now.pane)));
    let had_focus = gone.any(|gone| gone.place.focus_visible_within_signal().get_untracked());
    let is_new = |now: &&Standing| !stood.iter().any(|before| before.is_still(&now.pane));
    let is_leaving = |layout: &Layout| layout.focus().is_leaving_for_the_message_box(Part::Panes);
    let stays = !self.layout.as_ref().is_some_and(is_leaving);
    stand.iter().find(is_new).filter(|_| had_focus && stays)
  }
}

fn named(pane: &Pane) -> &'static str {
  match pane {
    Pane::Changes { .. } => "changes",
    Pane::Proposed { .. } => "proposed",
    Pane::File { .. } => "file",
    Pane::Helpers { .. } => "helpers",
    Pane::Tasks { .. } => "tasks",
    Pane::Browser => "browser",
  }
}

#[derive(Clone, PartialEq)]
pub struct OnePaneProps {
  pub chat: OpenChat,
  pub open: OpenPane,
  pub is_large: bool,
}

pub struct Top {
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Top {
  /// Whatever is chosen in a pane later, it is still told from the others by what it is made with here.
  pub fn new(desk: &Desk, pane: &Pane) -> Self {
    let (desk, pane) = (desk.clone(), pane.clone());
    let on_press = move |press| {
      let side = &desk.side;
      match press {
        Press::Add => desk.pages.add(&desk.known.shown().get_untracked()),
        Press::Pin => {
          let panes = side.panes().get_untracked();
          let is_pinned = panes.iter().any(|open| open.pinned && open.pane.is_like(&pane));
          side.pin(&pane, !is_pinned);
        }
        Press::Enlarge => side.enlarge(!side.large().get_untracked()),
        Press::Close => {
          let is_browser = pane == Pane::Browser;
          if is_browser && !desk.pages.may_put_away(&desk.known.shown().get_untracked()) {
            return;
          }
          side.close(&pane);
          // The focus was on the cross, which is gone.
          desk.places.to_message_box();
        }
      }
    };
    Self {
      on_press: Arc::new(on_press),
    }
  }

  pub fn heading(&self, props: &OnePaneProps, title: &str, note: Option<String>, lines: Option<Lines>) -> Heading {
    let pin = match (&props.open.pane, props.open.pinned) {
      (Pane::Proposed { .. }, _) => Pin::NotNow,
      (_, true) => Pin::On,
      (_, false) => Pin::Off,
    };
    Heading {
      id: named(&props.open.pane).into(),
      title: title.to_owned(),
      note,
      lines: lines.filter(|lines| lines.added + lines.removed > 0),
      adds: None,
      pin,
      is_large: props.is_large,
      on_press: self.on_press.clone(),
    }
  }
}
