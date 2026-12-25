use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::browser::Who;
use simpleharness_ui::details::{Browser, Page};
use simpleharness_ui::words::site;
use url::Url;

use super::{CardProps, Kept, card_if_any};
use crate::desk::Desk;
use crate::side::browser::name_of;
use crate::web::pages::OfChat;

pub struct BrowserOfChat {
  pages: Arc<OfChat>,
  is_open: Signal<bool>,
}

impl Component for BrowserOfChat {
  type Props = CardProps;

  fn create(ctx: &mut Ctx) -> Self {
    let chat = ctx.props::<CardProps>().chat.clone();
    Self {
      pages: Desk::of(ctx).pages.of(&chat),
      is_open: Kept::with(&chat).shows_all_pages,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let tabs = self.pages.tabs().get();
    let pages = tabs.iter().filter_map(|tab| {
      let page = tab.page.as_ref()?;
      let address = page.address().get();
      let site = Url::parse(&address).map(|address| site(&address)).unwrap_or_default();
      Some(Page {
        number: tab.number,
        name: name_of(&page.title().get(), &address),
        site: site.into(),
        who: Who::You,
      })
    });
    let pages: Vec<_> = pages.collect();
    let card = (!pages.is_empty()).then(|| Browser {
      pages: pages.into(),
      is_open: self.is_open.clone(),
      on_press: ctx.props::<CardProps>().on_press.clone(),
    });
    card_if_any(card)
  }
}
