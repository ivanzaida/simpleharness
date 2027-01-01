//! What a window says goes to a model. So it says only what a [`Does`] asks for, never what stands in a field for a password, and
//! for as long as the person has the page to themselves nothing at all but what [`Does::List`] names.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::turn::Image;

pub const INSIDE: &str = include_str!("pages/inside.js");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedPage {
  pub number: u64,
  /// As in `https://example.com`. Nothing is done or read at another one ([`WhyNot::Elsewhere`]), but [`Does::Close`] at any. The
  /// person need not have allowed it for that, nor for [`Does::Ask`].
  pub site: String,
}

/// Each is done whole or not at all, and is answered once the page has come to rest. Times are in milliseconds. Where `within` can
/// be left out, the window decides how long it tries, and answers after that with what was in the way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
  /// If it fails or is given up, no page stays open.
  Show(Url),
  /// At once, the oldest first. A page that the person only has in hand for now (they type, have taken it over or are asked) is
  /// there with its address, `let_in` and `by_way_of` alone. One that is theirs alone is left out, and nothing says that there is one.
  List,
  Look {
    of: Option<On>,
  },
  Click {
    on: On,
    twice: bool,
    #[serde(default)]
    within: Option<Within>,
  },
  Fill {
    on: On,
    text: String,
    #[serde(default)]
    within: Option<Within>,
  },
  /// As Playwright writes them: `Enter`, `Control+a`.
  Press {
    on: Option<On>,
    keys: String,
    #[serde(default)]
    within: Option<Within>,
  },
  /// By the words of the choice, or by its value.
  Choose {
    on: On,
    choice: String,
    #[serde(default)]
    within: Option<Within>,
  },
  /// A form that has led to a page is not sent again for it.
  GoBack {
    #[serde(default)]
    within: Option<Within>,
  },
  GoForward {
    #[serde(default)]
    within: Option<Within>,
  },
  /// In the same page, and only to its own site.
  GoTo {
    /// A whole one, or a part of one that begins where the page is.
    address: String,
    #[serde(default)]
    within: Option<Within>,
  },
  /// In pixels of CSS.
  Scroll {
    right: f64,
    down: f64,
  },
  /// What does not come within its time is [`WhyNot::TooLate`].
  WaitForText {
    text: String,
    is_there: bool,
    within: u64,
  },
  /// Without `other_than` it is answered at once.
  WaitForAddress {
    other_than: Option<Url>,
    within: u64,
  },
  Picture(Shot),
  /// Only for [`PageNow::problems`], which comes with every other answer as well.
  Problems,
  /// The chat asks once [`PageWaits`](crate::messages::Ask::PageWaits) says that the words are to be seen. The page is then the
  /// person's until [`LeavePage`](crate::messages::News::LeavePage), at any site, and the window answers only with why not.
  Ask(String),
  Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Within {
  pub left: u64,
  /// It was tried at another site before, and [`WhyNot::Elsewhere`] said that this is left. Otherwise the time begins with the first
  /// try that fails, and what waits for another agent before that has lost none.
  #[serde(default)]
  pub runs: bool,
}

impl Within {
  pub fn new(left: u64) -> Self {
    Self { left, runs: false }
  }
}

/// Of [`Does::Press`]: the window does this itself, for the browser is told of keys only what a page may know, and would send a form
/// once more.
pub fn loads_again(keys: &str) -> bool {
  let keys = keys.to_ascii_lowercase();
  let mut held: Vec<&str> = keys.split('+').collect();
  let key = held.pop();
  held.retain(|held| *held != "shift");
  matches!(
    (key, &held[..]),
    (Some("f5"), [] | ["control" | "controlormeta"]) | (Some("r"), ["control" | "controlormeta" | "meta"])
  )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum On {
  /// From the last [`Said::Text`] of this page.
  Number(u64),
  /// In quotation marks it is all that stands there, else a part of it.
  Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shot {
  InSight,
  Whole,
  Only(On),
}

pub type PageAnswer = Result<Said, WhyNot>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
  Pages(Vec<PageNow>),
  Done(PageNow),
  Text {
    page: PageNow,
    text: String,
  },
  Picture {
    page: PageNow,
    picture: Image,
    is_cut: bool,
  },
  Closed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageNow {
  /// The window never gives it to another page.
  pub number: u64,
  /// If this is not at the allowed site, the agent may not see that page yet, and all of the following is empty.
  pub address: Url,
  #[serde(default)]
  pub title: String,
  /// The person has let agents into a page of theirs, for the site where it is now. Nobody is asked about that site again.
  #[serde(default)]
  pub let_in: bool,
  /// As in [`AllowedPage::site`]: over which other sites it has come here since it was last told of, in this order. Where the
  /// person has led it is among them only if it has gone on from there by itself.
  #[serde(default)]
  pub by_way_of: Vec<String>,
  /// Only what came up while the page was at the allowed site and was not the person's. The rest is not told later either.
  /// All of that which the window still knows, for each agent hears of it by itself. The newest 50 will do.
  #[serde(default)]
  pub problems: Vec<Problem>,
  /// Only while this was done. The same is left out as in [`problems`](Self::problems).
  #[serde(default)]
  pub happened: Vec<Happened>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
  /// Higher than that of each one before it in this page.
  pub number: u64,
  /// As in [`AllowedPage::site`]: where the page was then, or was to go if it did not get there.
  pub site: String,
  pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Happened {
  /// As in [`Problem::site`].
  pub site: String,
  pub what: Refused,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refused {
  /// It was answered with "Cancel".
  Dialog(String),
  File,
  Window(Url),
  Download(Url),
  Program(Url),
  /// As in [`AllowedPage::site`]: to where an agent wanted to take a page of the person, which stays at the site that they have
  /// let agents into. `None` if they had the page meanwhile.
  Site(Option<String>),
}

/// What only the person can end, and may not know of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonHas {
  AnsweredThePage,
  LeftThePage,
}

/// Then nothing was done. Only of [`WhyNot::Closed`], [`WhyNot::OnlyTheirs`] and [`WhyNot::Unclear`] nobody knows that, for they
/// can come in the middle of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNot {
  NoPages,
  /// Also if it was closed before this was asked.
  Closed,
  OnlyTheirs,
  OnlyTheyClose,
  Elsewhere {
    address: Url,
    /// As in [`PageNow::by_way_of`].
    #[serde(default)]
    by_way_of: Vec<String>,
    /// Of the time of what was asked, in milliseconds. `None` if none of it has run yet.
    #[serde(default)]
    left: Option<u32>,
  },
  /// The person came into the page while it was done.
  Unclear,
  TooLate,
  /// In words for the agent. Those of the page can be among them, so all of it is told as such. Of a page at another site than
  /// the allowed one nothing is in there, not even its address.
  Failed(String),
}
