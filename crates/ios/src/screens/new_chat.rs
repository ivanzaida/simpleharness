use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use crate::look::{GROUP, MARGIN, Size};
use crate::parts::buttons::prominent;
use crate::parts::rows::{INSET, ListRow, group};
use crate::parts::sheet::sheet;
use crate::parts::{ALL, divider, field};
use crate::phone::{Phone, Sent};
use crate::stubs::Stub;

const FIELD: f32 = 200.0;

#[derive(Clone)]
pub struct NewChat {
  pub phone: Phone,
  pub open: Signal<bool>,
}

impl PartialEq for NewChat {
  fn eq(&self, other: &Self) -> bool {
    self.phone == other.phone && self.open.id() == other.open.id()
  }
}

pub struct NewChatSheet {
  text: Signal<String>,
}

impl Component for NewChatSheet {
  type Props = NewChat;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      text: Signal::new(String::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let NewChat { phone, open } = ctx.props::<NewChat>().clone();
    let text = self.text.clone();
    let navigator = ctx.navigator();
    let title = |ctx: &mut Ctx| Words::of(ctx).t("sheets.new_chat");
    sheet(ctx, open.clone(), true, title, move |ctx| {
      let words = Words::of(ctx);
      let new = &phone.world.new;
      let choice = |id, symbol, says: &str, value: &str, stub: Stub| {
        let row = ListRow {
          id,
          symbol,
          says,
          value: Some(value),
          ends_with: Some("chevrons-up-down"),
          shade: Shade::Text,
        };
        row.row(move || stub.stands_in())
      };
      let line = || divider(Shade::Edge, INSET, MARGIN);
      let choices = [
        choice(
          "new-project",
          "folder",
          &words.t("sheets.project"),
          &new.project,
          Stub::NewChatProject,
        ),
        line(),
        choice(
          "new-agent",
          "bot",
          &words.t("sheets.agent"),
          &new.agent,
          Stub::NewChatAgent,
        ),
        line(),
        choice(
          "new-mode",
          "shield",
          &words.t("sheets.mode"),
          &new.mode,
          Stub::NewChatMode,
        ),
      ];
      let hint = words.t("sheets.what");
      let field = field(ctx, "first-message", text.clone(), &hint, Size::Body.wrapped())
        .multiline()
        .size(ALL, ALL);
      let field = Column::new()
        .width(ALL)
        .height(FIELD)
        .padding(MARGIN)
        .rounded(GROUP)
        .background(Shade::Raised2)
        .child(field);
      let (phone, open, text, navigator) = (phone.clone(), open.clone(), text.clone(), navigator.clone());
      let start = prominent("start-chat", &words.t("sheets.start"), move || {
        Stub::NewChatStart.stands_in();
        let opens = &phone.world.new.opens;
        let live = phone.live(opens);
        let own = text.get_untracked().trim().to_owned();
        if !own.is_empty() {
          live.sent.update(|sent| {
            sent.push(Sent {
              text: own,
              has_picture: false,
            });
          });
        }
        live.is_listed.set(true);
        text.set(String::new());
        open.set(false);
        if let Some(navigator) = &navigator {
          navigator.push(format!("/chat/{opens}"));
        }
      });
      (vec![group(Shade::Raised2, choices), field.into()], start)
    })
  }
}
