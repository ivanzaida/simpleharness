//! A person sees these pages too, with what they have typed there and where they are signed in. So a window says of them only what
//! a [`Does`] asks for, only of a page that agents may be in, never what stands in a field for a password, and nothing at all as
//! long as the page is the person's.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::turn::Image;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedPage {
  /// As the window has it in [`PageNow::number`].
  pub number: u64,
  /// As in `https://example.com`. If the page is at another one, nothing is done or read there: [`WhyNot::Elsewhere`].
  pub site: String,
}

/// Each is done whole or not at all, and is answered once the page has come to rest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
  /// Has no page yet, like the next one. If it fails or is given up, no page stays open.
  Show(Url),
  /// All pages of the chat that agents may be in, at once and the oldest first. Of the others it says nothing, not even that
  /// they are there.
  List,
  Look {
    of: Option<On>,
  },
  Click {
    on: On,
    twice: bool,
  },
  /// Takes the place of what stood there.
  Fill {
    on: On,
    text: String,
  },
  /// As Playwright writes them: `Enter`, `Control+a`.
  Press {
    on: Option<On>,
    keys: String,
  },
  /// By the words of the choice, or by its value.
  Choose {
    on: On,
    choice: String,
  },
  /// In pixels.
  Scroll {
    right: f64,
    down: f64,
  },
  /// Times are in milliseconds, and what does not come within them is [`WhyNot::TooLate`].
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
  /// Shows these words to the person and gives them the page, also if that goes to another site meanwhile. With
  /// [`Ask::PageWaits`](crate::messages::Ask::PageWaits) the window says that they are there, and then the question comes into the
  /// chat, as [`Question::InPage`](crate::chat::Question::InPage). It has no other answer than why not, and ends with
  /// [`News::LeavePage`](crate::messages::News::LeavePage).
  Ask(String),
  Close,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum On {
  /// From the last [`Said::Text`] of this page.
  Number(u64),
  /// Words that stand there. In quotation marks they are all of it.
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

/// All but the first and the last say where the page is after it.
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
    /// The page is larger than what is in it.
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
  /// All that the window still knows, for each agent hears of them by itself. The newest 50 will do.
  #[serde(default)]
  pub problems: Vec<Problem>,
  /// While this was done.
  #[serde(default)]
  pub happened: Vec<Happened>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
  /// Higher than that of each one before it in this page.
  pub number: u64,
  pub text: String,
}

/// None of it was let through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Happened {
  /// With its words. It was answered with "Cancel".
  Dialog(String),
  WantedFile,
  WantedWindow(Url),
  WantedDownload(Url),
  WantedProgram(Url),
}

/// Then nothing was done. Only of [`WhyNot::Closed`] nobody knows that, for it can come in the middle of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNot {
  /// This window can show none at all.
  NoPages,
  /// By the person, also before this was asked.
  Closed,
  /// The person keeps it for themselves.
  OnlyTheirs,
  /// It is the person's own, and only they close it.
  NotToClose,
  Elsewhere(Url),
  TooLate,
  /// In words for the agent. Those of the page can be among them, so all of it is told as such.
  Failed(String),
}
