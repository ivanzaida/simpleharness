use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Text};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::visible::written_out;

use crate::i18n::Words;
use crate::rows::cut;
use crate::theme::{Radius, Shade, Space, Type};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperTask {
  pub from: Arc<str>,
  pub text: Arc<str>,
  /// Written while the helper was at work already.
  pub is_later: bool,
}

impl From<HelperTask> for Element {
  fn from(task: HelperTask) -> Self {
    Element::component::<TaskView>(task)
  }
}

struct TaskView;

impl Component for TaskView {
  type Props = HelperTask;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let task = ctx.props::<HelperTask>();
    let key = if task.is_later { "mail.from" } else { "helper_task.from" };
    let from = Words::of(ctx).t_args(
      key,
      [(if task.is_later { "who" } else { "agent" }, written_out(&task.from))],
    );
    let lines: Vec<_> = task.text.trim_end().lines().map(written_out).collect();
    Column::new()
      .width(ALL)
      .spacing(Space::Xs)
      .padding_horizontal(Space::Md)
      .padding_vertical(Space::Sm)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .child(cut(&from, Type::Label).color(Shade::Soft))
      .child(
        Text::new(&lines.join("\n"))
          .variant(Type::Label.wrapped())
          .selectable(true),
      )
  }
}
