use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRect, ElementRef, RectObserver};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::settings::Project;
use simpleharness_ui::chat::begins;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Space;

use super::{ALL, BESIDE, WIDEST};
use crate::chat::message_box::{MessageBox, MessageBoxProps};
use crate::chat::refused::{Refused, RefusedProps};
use crate::chat::under_box::{UnderBox, UnderBoxProps};
use crate::desk::Desk;
use crate::frame::room::Layout;
use crate::known::OpenChat;
use crate::runner_gone::{RunnerLine, RunnerLineProps};

/// Where all stood on the screen before the first message made it a chat.
#[derive(Clone, Default)]
pub struct Begins(Arc<Mutex<Option<Stood>>>);

#[derive(Clone)]
pub struct Stood {
  pub message_box: (f32, f32),
  /// On the page, with the name of the project.
  pub heading: Option<(String, ElementRect)>,
}

impl Begins {
  pub fn stood(&self) -> Option<Stood> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
  }
}

impl PartialEq for Begins {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

#[derive(Clone, PartialEq)]
pub struct NewChatProps {
  pub chat: OpenChat,
  pub begins: Begins,
}

pub struct NewChat {
  desk: Desk,
  page: ElementRef,
  heading: ElementRef,
  message_box: ElementRef,
  project: Arc<Mutex<Option<String>>>,
  _watches: [RectObserver; 3],
}

impl Component for NewChat {
  type Props = NewChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (page, begins) = (
      Layout::of(ctx).over_anchor().clone(),
      ctx.props::<NewChatProps>().begins.clone(),
    );
    let (heading, message_box) = (ElementRef::new(), ElementRef::new());
    let project = Arc::<Mutex<Option<String>>>::default();
    let watches = [&page, &heading, &message_box].map(|watched| {
      let (page, heading, message_box) = (page.clone(), heading.clone(), message_box.clone());
      let (begins, project) = (begins.clone(), project.clone());
      watched.add_rect_observer_before_paint(move |_| {
        let (page, at) = (page.bounds(), heading.bounds());
        let at = ElementRect {
          x: at.x - page.x,
          y: at.y - page.y,
          ..at
        };
        let project = project.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let stood = message_box.bounds();
        *begins.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Stood {
          message_box: (stood.x, stood.y),
          heading: project.map(|name| (name, at)),
        });
      })
    });
    Self {
      desk: Desk::of(ctx),
      page,
      heading,
      message_box,
      project,
      _watches: watches,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<NewChatProps>().chat.clone();
    let project = chat.project.get().and_then(|folder| {
      let settings = self.desk.known.settings().get();
      settings
        .project(&folder)
        .map(|project| Project::name(project).to_owned())
    });
    *self.project.lock().unwrap_or_else(PoisonError::into_inner) = project.clone();
    let heading = project.map(|name| {
      Column::new()
        .width(ALL)
        .ref_element(self.heading.clone())
        .child(begins(&Words::of(ctx), &name))
    });
    let runner = ctx.mount_keyed::<RunnerLine>("runner", RunnerLineProps { chat: chat.clone() });
    let refused = ctx.mount_keyed::<Refused>("refused", RefusedProps { chat: chat.clone() });
    let message_box = Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .ref_element(self.message_box.clone())
      .child(ctx.mount_keyed::<MessageBox>("message-box", MessageBoxProps { chat: chat.clone() }));
    let writes = Column::new()
      .width(ALL)
      .flex_shrink(1.0)
      .child(runner)
      .child(refused)
      .child(message_box)
      .child(
        Column::new()
          .width(ALL)
          .padding_top(Space::Sm)
          .child(ctx.mount_keyed::<UnderBox>("under-box", UnderBoxProps { chat })),
      );
    let middle = Column::new()
      .width(ALL)
      .max_width(WIDEST)
      .flex_shrink(1.0)
      .spacing(Space::Xl)
      .padding_bottom(Space::Section)
      .with_children(heading)
      .child(writes);
    Column::new()
      .size(ALL, ALL)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .padding_horizontal(BESIDE)
      .padding_bottom(Space::Sm)
      .ref_element(self.page.clone())
      .child(middle)
  }
}
