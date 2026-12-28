use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Column, Row};
use lurq::core::ElementRef;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{MenuItem, Styled};

use crate::clock::Clock;
use crate::controls::{ON, icon_button_in_list};
use crate::i18n::Words;
use crate::menu::{Handle, item, menu};
use crate::rows::row;
use crate::words::{Ago, in_one_line};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Replace,
  Remove,
}

/// What is pressed has an id that ends with this one, `options-secret-1` for `secret-1`.
#[derive(Clone)]
pub struct SecretRow {
  pub id: Arc<str>,
  pub name: String,
  pub purpose: String,
  pub says_everywhere: bool,
  /// In milliseconds since 1970.
  pub used: Option<u64>,
  pub options: ElementRef,
  /// Made once, in `create`: a new one in each `render` would render the row each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for SecretRow {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.name, &self.purpose) == (&other.id, &other.name, &other.purpose)
      && (self.says_everywhere, self.used) == (other.says_everywhere, other.used)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<SecretRow> for Element {
  fn from(secret: SecretRow) -> Self {
    Element::component_keyed::<Secret>(secret.id.clone(), secret)
  }
}

struct Secret {
  clock: Clock,
  menu: Handle,
}

impl Component for Secret {
  type Props = SecretRow;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      clock: Clock::of(ctx),
      menu: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let secret = ctx.props::<SecretRow>().clone();
    let words = Words::of(ctx);
    let used = secret.used.map(|used| Ago::of(used, self.clock.by_the_minute()));
    let purpose = in_one_line(&secret.purpose);
    let detail = match (purpose.is_empty(), secret.says_everywhere) {
      (true, false) => None,
      (true, true) => Some(words.t("secrets.everywhere").to_string()),
      (false, false) => Some(purpose),
      (false, true) => Some(
        words
          .t_args("secrets.for_everywhere", [("purpose", purpose)])
          .to_string(),
      ),
    };
    let shown = row(&secret.name)
      .id(&*secret.id)
      .symbol("key-round")
      .code()
      .tall()
      .note(&*words.used(used));
    let shown = match detail {
      Some(detail) => shown.detail(detail),
      None => shown,
    };
    let options = icon_button_in_list("ellipsis", &words.t("secrets.more"))
      .describe("a11y_name", words.t_args("common.of.more", [("name", &secret.name)]))
      .state(ON, self.menu.is_open());
    let options = self.menu.on(options).id(format!("options-{}", secret.id)).mount(ctx);
    let options = Row::new().ref_element(secret.options.clone()).child(options);
    let menu = menu(&self.menu)
      .id(format!("menu-{}", secret.id))
      .placement(Placement::BottomEnd)
      .item(line(&secret, &words, "secrets.replace", "refresh-cw", Press::Replace))
      .item(line(&secret, &words, "common.remove", "trash-2", Press::Remove));
    Column::new().width(ALL).child(shown.control(options)).child(menu)
  }
}

fn line(secret: &SecretRow, words: &Words, key: &str, symbol: &'static str, press: Press) -> MenuItem {
  let (on_press, id) = (secret.on_press.clone(), key.rsplit('.').next().unwrap_or(key));
  item(&words.t(key))
    .icon(symbol)
    .id(format!("{id}-{}", secret.id))
    .on_select(move || on_press(press))
}
