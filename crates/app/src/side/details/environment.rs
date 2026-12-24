use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::details::Environment;
use simpleharness_ui::signals::until;

use super::{CardProps, card_if_any};
use crate::desk::Desk;
use crate::known::OpenChat;

pub struct EnvironmentOfChat {
  desk: Desk,
}

impl Component for EnvironmentOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let CardProps { chat, on_press } = ctx.props::<CardProps>().clone();
    let around = chat.surroundings.get();
    let card = chat.project.get().map(|folder| {
      let settings = self.desk.known.settings().get();
      Environment {
        trusted: settings.project(&folder).map_or(0, |project| project.trusted.len()),
        folder: folder.into(),
        branch: around
          .as_ref()
          .and_then(|around| around.branch.as_deref().map(Arc::from)),
        instructions: around.map(|around| around.instructions.as_slice().into()),
        on_press,
      }
    });
    card_if_any(card)
  }
}

pub fn asks_for_instructions(desk: &Desk, chat: &OpenChat, request: Arc<str>) {
  desk.places.to_message_box();
  let text = chat.in_box_untracked().text;
  if text.with_untracked(|text| text.contains(&*request)) {
    return;
  }
  if !chat.sending.get_untracked() {
    write_behind(&text, &request);
    return;
  }
  // The box is emptied once the runner has what is in it now.
  let chat = chat.clone();
  desk.runtime().spawn(async move {
    until(&chat.sending, |is_sending| !is_sending).await;
    write_behind(&chat.in_box_untracked().text, &request);
  });
}

fn write_behind(text: &Signal<String>, request: &str) {
  text.update(|text| {
    // Two presses can wait for the same message, and then both come here at once.
    if text.contains(request) {
      return;
    }
    if text.trim().is_empty() {
      text.clear();
    }
    let gap = match &**text {
      "" => "",
      text if text.ends_with("\n\n") => "",
      text if text.ends_with('\n') => "\n",
      _ => "\n\n",
    };
    text.push_str(gap);
    text.push_str(request);
  });
}
