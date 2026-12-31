use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::changes::Lines;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::pane::{Pane, PaneTabs, Press, Sum, Tab, framed, pane};

use super::{EACH, can_be_opened, tab};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDE: f32 = 520.0;
const HIGH: f32 = 560.0;

pub struct Frame {
  stands: Signal<Stands>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

#[derive(Clone, Copy)]
struct Stands {
  is_large: bool,
  is_closed: bool,
}

pub struct Title {
  pub id: &'static str,
  pub symbol: &'static str,
  pub title: String,
  pub note: String,
  pub lines: Option<Lines>,
}

impl Frame {
  pub fn new(ctx: &mut Ctx) -> Self {
    let stands = ctx.signal(Stands {
      is_large: false,
      is_closed: false,
    });
    let on_press = {
      let stands = stands.clone();
      Arc::new(move |press| {
        stands.update(|stands| match press {
          Press::Enlarge => stands.is_large = !stands.is_large,
          Press::Close | Press::CloseTab(_) => stands.is_closed = true,
          Press::Front(_) | Press::Add(_) => {}
        });
      })
    };
    Self { stands, on_press }
  }

  pub fn draws(&self, title: Title, fills: impl FnOnce(Pane) -> Pane) -> Element {
    let Stands { is_large, is_closed } = self.stands.get();
    if is_closed {
      let stands = self.stands.clone();
      let opens = quiet("Open it again")
        .id(format!("open-{}", title.id))
        .on_click(move |_| stands.update(|stands| stands.is_closed = false));
      return Row::new().child(opens).into();
    }
    let key: Arc<str> = title.id.into();
    let tabs = PaneTabs {
      id: format!("pane-of-{key}").into(),
      front: Some(key.clone()),
      tabs: [Tab {
        key,
        symbol: title.symbol,
        name: title.title.into(),
        whole: None,
      }]
      .into(),
      adds: can_be_opened(title.id),
      is_large,
      focus_goes_elsewhere: false,
      on_press: self.on_press.clone(),
    };
    let sum = Sum {
      note: Some(title.note.into()),
      lines: title.lines,
    };
    let width = if is_large { ALL } else { Dimension::Px(WIDE) };
    Column::new()
      .width(width)
      .max_width(ALL)
      .height(HIGH)
      .child(framed(tabs, fills(pane(sum))))
      .into()
  }
}

#[derive(Clone, PartialEq)]
pub struct Begins {
  id: &'static str,
  many: usize,
}

/// The one that is in front comes last in `before`.
pub struct TabsToTry {
  tabs: Signal<Vec<Tab>>,
  before: Signal<Vec<Arc<str>>>,
  is_large: Signal<bool>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl TabsToTry {
  pub fn shown(id: &'static str, many: usize) -> Element {
    Element::component_keyed::<Self>(id, Begins { id, many })
  }
}

impl Component for TabsToTry {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let Begins { id, many } = ctx.props::<Begins>().clone();
    let first: Vec<Tab> = EACH[..many].iter().map(|one| tab(id, *one)).collect();
    let before = ctx.signal(first.iter().map(|tab| tab.key.clone()).collect::<Vec<_>>());
    let (tabs, is_large) = (ctx.signal(first), ctx.signal(false));
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (tabs, before, is_large) = (tabs.clone(), before.clone(), is_large.clone());
      Arc::new(move |press| match press {
        Press::Front(key) | Press::Add(key) => {
          if tabs.with_untracked(|tabs| tabs.iter().all(|tab| tab.key != key)) {
            let one = EACH.iter().map(|one| tab(id, *one)).find(|tab| tab.key == key);
            tabs.update(|tabs| tabs.extend(one.clone()));
          }
          before.update(|before| {
            before.retain(|before| *before != key);
            before.push(key.clone());
          });
        }
        Press::CloseTab(key) => {
          tabs.update(|tabs| tabs.retain(|tab| tab.key != key));
          before.update(|before| before.retain(|before| *before != key));
        }
        Press::Enlarge => is_large.update(|is_large| *is_large = !*is_large),
        Press::Close => {}
      })
    };
    Self {
      tabs,
      before,
      is_large,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let id = ctx.props::<Begins>().id;
    PaneTabs {
      id: id.into(),
      tabs: self.tabs.get().into(),
      front: self.before.get().last().cloned(),
      adds: can_be_opened(id),
      is_large: self.is_large.get(),
      focus_goes_elsewhere: false,
      on_press: self.on_press.clone(),
    }
  }
}
