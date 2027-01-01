mod address;
mod agent;
mod asks;
mod download;
mod in_use;
mod instead;
mod left_behind;
mod menus;
mod new_page;
mod opened;
mod small_box;
mod tabs;

use lurq::components::Row;
use lurq::layout::Alignment;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;

pub use self::address::{AddressRow, Press};
pub use self::agent::{AgentAsks, AgentRow, At, Reply};
pub use self::asks::{Given, PageAsks, Question, Wish};
pub use self::download::{Download, Saves, Saving};
pub use self::in_use::{Answer, InUse, Uses};
pub use self::instead::{Does, Fault, Instead, Why};
pub use self::left_behind::LeftBehind;
pub use self::new_page::{Before, NewPage, Running};
pub use self::opened::{Choice, Chosen, Command, Opened, Opens, Picker, Picks, PlaceInPage};
pub(crate) use self::tabs::that_fit;
pub use self::tabs::{OnTab, Tab, Tabs, Who};
use crate::theme::{Shade, Space, height};

const ALL: Dimension = Dimension::Pct(100.0);

fn line() -> Border {
  Border::inside(1.0, Shade::Line)
}

fn strip() -> Row {
  Row::new()
    .width(ALL)
    .flex_shrink(0.0)
    .min_height(height::TITLE_BAR)
    .padding_horizontal(Space::Sm)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .border_bottom(line())
}
