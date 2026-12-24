use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_ui::chat::goes_on_from;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Space;

use super::ALL;
use crate::desk::Desk;
use crate::place::Place;
use crate::story::Key;

#[derive(Clone, PartialEq)]
pub struct GoesOnProps {
  pub key: Key,
  pub from: ChatId,
  /// As it was called then. By now it can have another name.
  pub title: String,
}

pub struct GoesOn {
  title_now: Memo<Option<String>>,
  on_open: Arc<dyn Fn() + Send + Sync>,
}

impl Component for GoesOn {
  type Props = GoesOnProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, from) = (Desk::of(ctx), ctx.props::<GoesOnProps>().from);
    let chats = desk.known.chats().clone();
    Self {
      title_now: ctx.memo(move || {
        chats.with(|chats| {
          let own = chats.iter().find(|shown| shown.chat.id == from);
          own.map(|own| own.chat.title.clone())
        })
      }),
      on_open: Arc::new(move || desk.places.go(Place::Chat(from))),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let GoesOnProps { key, title, .. } = ctx.props::<GoesOnProps>().clone();
    let now = self.title_now.get();
    let on_open = now.is_some().then(|| self.on_open.clone());
    let name = match now.unwrap_or(title) {
      title if title.is_empty() => Words::of(ctx).t("words.new_chat"),
      title => title.into(),
    };
    let line = goes_on_from(ctx, &format!("goes-on-{key}"), &name, on_open);
    Column::new().width(ALL).padding_top(Space::Sm).child(line)
  }
}
