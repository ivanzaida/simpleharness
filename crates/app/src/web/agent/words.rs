use serde_json::Value;

use crate::web::Missing;

pub const NO_ANSWER: &str = "The page does not answer: a script of it works without end, or it waits for something. Look for a loop \
                         in its script. The user can load it again.";
pub const NOT_DRAWN: &str = "There is no picture, for the page answers but draws nothing. It may still wait for something that it \
                         needs first, such as a stylesheet. `look()` says what is there.";
pub const NOT_UNDERSTOOD: &str = "What the page shows was not understood.";
pub const NO_PICTURE: &str = "There is no picture, for one would show what the user has typed for nobody else: a password, a code, \
                          a card, or something in a frame of another site. `look()` says all the rest. It is there again once the page \
                          has gone on, or that is no longer in sight.";
pub const BROKE_OFF: &str = "The page went on, or broke, in the middle of it, so nobody knows whether it was still done. Look at it \
                         before you do it again.";
pub const CLIPBOARD: &str =
  "What is in the clipboard is the user's, so nothing is copied or pasted here. `fill` writes a text.";
pub const BROKE: &str = "The page broke, for its program failed or needed too much memory. Nobody knows how far it got. The browser \
                     loads it again by itself, so look at it before you go on.";
pub const ON_ITS_WAY: &str = "The page is on its way to another address, where nothing has answered yet.";
pub const INTO_A_FRAME: &str = "The press went into a frame that cannot be looked into. What it did there is to be seen with \
                                `screenshot()`.";
pub const ONE_LINE: &str = "The field takes one line, and the text has several. To press Enter in it, call `press(\"Enter\")` \
                            afterwards.";
pub const ASKS_WHO_IT_IS: &str = "The site asks for a name and a password in a dialog of the browser, which was answered with \
                                  \"Cancel\". Only the user can give them: ask them with `ask` to load the page again and to \
                                  sign in.";
pub const ASKS_BEFORE_IT_IS_LEFT: &str = "The page asks first whether it may be left, for what is written in it would be lost. That is \
                                          the user's to say, so it was answered with \"Cancel\" and the page is still where it was.";
pub const GOES_NOWHERE: &str = "The page wanted to go to an address that is neither `http` nor `https`, such as a file that a script \
                                has made. That is not shown beside the chat, so it stayed where it is.";
pub const ONLY_THE_USER_ALLOWS: &str = "The page asked for something that only the user can allow, such as the microphone or where \
                                        they are. It was refused.";
pub const NOTHING_BEFORE: &str = "There is no page before this one to go back to, so it stayed where it is.";
pub const NOTHING_AFTER: &str = "There is no page after this one to go forward to, so it stayed where it is.";
pub const NO_ADDRESS: &str = "That is no address, so the page stayed where it is.";
pub const ONLY_ITS_SITE: &str = "The page stays at the site where it is, with the same scheme, host and port, so it did not go there. \
                                 `browser.show` opens a page of its own for another site.";
pub const STILL_ON_ITS_WAY: &str = "The page has not come yet: its server takes longer than was waited for, and until then the one \
                                    before is still there. `waitForURL` waits on for its address.";
pub const ONLY_WEB: &str = "Only pages with `http` or `https` are shown.";
pub const NOT_KNOWN: &str = "The window did not understand what is to be done there.";

pub fn made_something_else(field: u64, now: Option<&str>) -> String {
  let now = now.map(|now| format!(" It holds {} now.", Value::from(now)));
  let made = format!("The page has made something else of what was written into the field {field}.");
  made + &now.unwrap_or_default()
}

pub fn missing(missing: Missing, site: &str) -> String {
  match missing {
    Missing::NoInternet => "This computer has no connection to the internet at the moment.".into(),
    Missing::NoSuchSite => format!("There is no such site as {site}."),
    Missing::NoAnswer => {
      format!("{site} does not answer. If it is a server of the project, look whether it runs and what it prints.")
    }
    Missing::NoBrowser => "The browser of the window does not start. Use `page` instead.".into(),
    Missing::Other => "There is no page to be seen there: it could not be loaded, or it is no page but a file.".into(),
  }
}
