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
use crate::known::OpenChat;
use crate::place::{OpenPane, Pane};
use crate::side::changes::{Changes, Proposed};
use crate::side::file::File;

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, PartialEq)]
pub struct PanesProps {
  pub chat: OpenChat,
}

pub struct Panes {
  desk: Desk,
  focus: FocusHandle,
  stood: Ref<Vec<Standing>>,
  into_proposed: ElementRef,
}

#[derive(Clone)]
struct Standing {
  pane: Pane,
  place: ElementRef,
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
      focus: ctx.focus_handle(),
      stood: Ref::new(Vec::new()),
      into_proposed: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<PanesProps>().chat.clone();
    let side = &self.desk.side;
    let (panes, is_large, led) = (side.panes().get(), side.large().get(), side.led().get());
    let stand = self.stand(&panes);
    if self.gives_its_place_with_the_focus(&stand) {
      ctx.focus(&self.into_proposed);
    }
    self.stood.set(stand.clone());
    let panes = panes.iter().zip(stand).map(|(open, Standing { place, .. })| {
      let props = OnePaneProps {
        chat: chat.clone(),
        open: open.clone(),
        is_large,
      };
      let pane = match &open.pane {
        Pane::Changes { .. } => ctx.mount_keyed::<Changes>("changes", props),
        Pane::Proposed { question } => ctx.mount_keyed::<Proposed>(&format!("proposed-{question}"), props),
        Pane::File { path } => {
          let project = chat.project.get().unwrap_or_default();
          ctx.mount_keyed::<File>(&format!("file-{path}-of-{project}"), props)
        }
        Pane::Helpers { .. } => ctx.mount_keyed::<Works>("helpers", props),
        Pane::Tasks { .. } => ctx.mount_keyed::<Works>("tasks", props),
      };
      let is_led_into = led.as_ref().is_some_and(|led| led.into.is_like(&open.pane));
      let is_proposed = matches!(open.pane, Pane::Proposed { .. });
      Column::new()
        .key(named(&open.pane))
        .ref_element(place)
        .width(ALL)
        .flex(1.0)
        .min_height(0.0)
        .with_children(is_led_into.then(|| way_in(side.way_in(), &self.focus)))
        .with_children(is_proposed.then(|| way_in(&self.into_proposed, &self.focus)))
        .child(pane)
    });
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
      let place = stood.iter().find(|before| before.is_still(pane));
      Standing {
        pane: pane.clone(),
        place: place.map_or_else(ElementRef::new, |before| before.place.clone()),
      }
    });
    stand.collect()
  }

  fn gives_its_place_with_the_focus(&self, stand: &[Standing]) -> bool {
    let stood = self.stood.get();
    let is_new = |now: &&Standing| !stood.iter().any(|before| before.is_still(&now.pane));
    let mut proposed = stand.iter().filter(|now| matches!(now.pane, Pane::Proposed { .. }));
    let mut gone = stood
      .iter()
      .filter(|before| !stand.iter().any(|now| before.is_still(&now.pane)));
    let has_focus = |gone: &Standing| gone.place.focus_visible_within_signal().get_untracked();
    proposed.any(|now| is_new(&now)) && gone.any(has_focus)
  }
}

fn named(pane: &Pane) -> &'static str {
  match pane {
    Pane::Changes { .. } => "changes",
    Pane::Proposed { .. } => "proposed",
    Pane::File { .. } => "file",
    Pane::Helpers { .. } => "helpers",
    Pane::Tasks { .. } => "tasks",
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
        Press::Pin => {
          let panes = side.panes().get_untracked();
          let is_pinned = panes.iter().any(|open| open.pinned && open.pane.is_like(&pane));
          side.pin(&pane, !is_pinned);
        }
        Press::Enlarge => side.enlarge(!side.large().get_untracked()),
        Press::Close => {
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
      pin,
      is_large: props.is_large,
      on_press: self.on_press.clone(),
    }
  }
}
