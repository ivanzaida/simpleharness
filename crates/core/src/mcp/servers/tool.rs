//! The tools of the servers as the agents get them.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock, ResourceContents, Tool as Told};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use simpleharness_link::visible::written_out;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use super::connection::sentence;
use super::{Link, schema};
use crate::agent::ToolAccess;
use crate::halves;
use crate::tools::approval::Need;
use crate::tools::picture::{self, Album};
use crate::tools::tool::{Act, Answer, Call, Plan, Tool};
use crate::tools::{ToolDefinition, text};

/// The model APIs take 64 characters. The CLIs get our tools as `mcp__harness__<name>`.
const LONGEST_NAME: usize = 64 - "mcp____".len() - ToolAccess::SERVER.len();
/// Every one is told to the model with every request, and costs the person each time. Those of a server that has too
/// many, or whose tools have too much to say, are found through `find_tools`.
const MOST_TOLD: usize = 40;
/// In bytes, of all that are told. It is what about 16,000 tokens hold.
const MOST_TOLD_BYTES: usize = 64 * 1024;
/// In bytes, of what one server says about one tool. Also a tool that was found is in every request from then on.
const LONGEST_DESCRIPTION: usize = 4 * 1024;
const LARGEST_SCHEMA: usize = 32 * 1024;
/// In bytes. The protocol advises 128.
const LONGEST_OWN_NAME: usize = 1024;
/// In bytes, of one answer. It is what about 25,000 tokens hold.
pub const LONGEST_ANSWER: usize = 100 * 1024;

/// One tool of one server.
pub struct ServerTool {
  name: String,
  told: Told,
  on_demand: bool,
  link: Arc<Link>,
}

/// A tool as we take it from its server, which may have said more about it than any model can be told. `None` if it cannot
/// even be named.
pub fn told(mut tool: Told) -> Option<Told> {
  if tool.name.len() > LONGEST_OWN_NAME {
    tracing::warn!("left out a tool of an MCP server, whose name is too long");
    return None;
  }
  let said = tool.description.take().map(String::from).or(tool.title.take());
  let mut description = said.map(|said| said.trim().to_owned()).unwrap_or_default();
  if description.len() > LONGEST_DESCRIPTION {
    description.truncate(description.floor_char_boundary(LONGEST_DESCRIPTION));
    description.push_str(" [The rest of this description is too long to be shown.]");
  }
  let schema = written(&tool.input_schema);
  if schema > LARGEST_SCHEMA {
    tool.input_schema = Arc::default();
    let note = format!(
      "[Its arguments are not described: with {} that is too long to be shown.]",
      size(schema)
    );
    description = format!("{description} {note}").trim_start().to_owned();
  }
  tool.description = Some(description.into());
  schema::complete(Arc::make_mut(&mut tool.input_schema));
  Some(tool)
}

/// Whether the person can see all of a tool's name. If not, it can look like the name of another one, and they could not
/// know which one they allow.
pub fn is_seen_whole(tool: &Told) -> bool {
  !tool.name.contains(char::is_control) && matches!(written_out(&tool.name), Cow::Borrowed(_))
}

/// How long a schema is, in bytes.
fn written(schema: &Map<String, Value>) -> usize {
  serde_json::to_string(schema).map_or(0, |schema| schema.len())
}

/// All tools of these servers. Those of one server are told to the model together or not at all, so that it does not see
/// half of what the server can do. Only one whose arguments a model API is known to refuse is always looked for:
/// `find_tools` describes them as text.
pub fn shelf(servers: Vec<(Arc<Link>, Arc<Vec<Told>>)>) -> Vec<Arc<dyn Tool>> {
  let entries: Vec<_> = servers
    .iter()
    .flat_map(|(link, tools)| tools.iter().map(|tool| (link.server.name.as_str(), &*tool.name)))
    .collect();
  let mut names = names(&entries).into_iter();

  let (mut told, mut bytes) = (0, 0);
  let mut shelf: Vec<Arc<dyn Tool>> = Vec::new();
  for (link, tools) in servers {
    let is_taken: Vec<_> = tools.iter().map(|tool| schema::is_taken(&tool.input_schema)).collect();
    let length = |tool: &Told| tool.description.as_ref().map_or(0, |said| said.len()) + written(&tool.input_schema);
    let lengths = tools.iter().zip(&is_taken).filter(|(_, is_taken)| **is_taken);
    let lengths: Vec<_> = lengths.map(|(tool, _)| length(tool)).collect();
    let length: usize = lengths.iter().sum();
    let has_room = told + lengths.len() <= MOST_TOLD && bytes + length <= MOST_TOLD_BYTES;
    if has_room {
      told += lengths.len();
      bytes += length;
    }
    for ((tool, is_taken), name) in tools.iter().zip(is_taken).zip(&mut names) {
      // The same tool twice.
      let Some(name) = name else { continue };
      shelf.push(Arc::new(ServerTool {
        name,
        told: tool.clone(),
        on_demand: !(has_room && is_taken),
        link: link.clone(),
      }));
    }
  }
  shelf
}

/// `<server>__<tool>` for each, none twice. `None` for a tool that is there already.
///
/// Where two would be called the same, both get an ending of their own. So a call for the one never reaches the other when
/// the first is switched off.
fn names(tools: &[(&str, &str)]) -> Vec<Option<String>> {
  let plain: Vec<_> = tools
    .iter()
    .map(|(server, tool)| allowed(&format!("{server}__{tool}")))
    .collect();
  let mut wanted: HashMap<&str, HashSet<(&str, &str)>> = HashMap::new();
  for (name, tool) in plain.iter().zip(tools) {
    wanted.entry(name).or_default().insert(*tool);
  }

  let mut given = HashSet::new();
  let name = |(plain, tool): (&String, &(&str, &str))| {
    let name = match wanted[plain.as_str()].len() {
      1 if plain.len() <= LONGEST_NAME => plain.clone(),
      _ => with_ending(plain, tool),
    };
    given.insert(name.clone()).then_some(name)
  };
  plain.iter().zip(tools).map(name).collect()
}

/// With only the letters that all model APIs take, and not beginning with a digit, which one of them refuses.
fn allowed(name: &str) -> String {
  let letter = |c: char| {
    if c.is_ascii_alphanumeric() || "_-".contains(c) {
      c
    } else {
      '_'
    }
  };
  let mut name: String = name.chars().map(letter).collect();
  if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
    name.insert(0, '_');
  }
  name
}

fn with_ending(plain: &str, (server, tool): &(&str, &str)) -> String {
  let hash = Sha256::digest(format!("{server}\0{tool}"));
  let ending = format!("_{:02x}{:02x}{:02x}{:02x}", hash[0], hash[1], hash[2], hash[3]);
  // It holds only ASCII, so it can be cut anywhere.
  format!("{}{ending}", &plain[..plain.len().min(LONGEST_NAME - ending.len())])
}

impl Tool for ServerTool {
  fn definition(&self) -> ToolDefinition {
    let (server, tool) = (&self.link.server.name, &self.told.name);
    let description = match self.told.description.as_deref() {
      None | Some("") => format!("The tool `{tool}` of the MCP server `{server}`."),
      Some(said) => said.to_owned(),
    };
    ToolDefinition {
      name: self.name.clone(),
      description,
      parameters: (*self.told.input_schema).clone().into(),
    }
  }

  fn on_demand(&self) -> bool {
    self.on_demand
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let arguments: Map<String, Value> = text::arguments(call.arguments)?;
    // The person need not decide about what cannot be done.
    self.link.connection()?;
    let needs = vec![Need::ServerTool {
      server: self.link.set_up(),
      tool: self.told.name.to_string(),
      arguments: call.arguments.clone(),
    }];
    let (link, tool) = (self.link.clone(), self.told.name.clone());
    let act = Act::run(async move {
      let request = CallToolRequestParams::new(tool).with_arguments(arguments);
      let began = Instant::now();
      let answer = link
        .ask(|connection| async move { connection.service().call_tool(request).await })
        .await?;
      let failed = answer.is_error == Some(true);
      let server = link.server.name.clone();
      let said = Said::gather(move |said| said.answer(answer, &server)).await?;
      if failed {
        return Err(said.without_images());
      }
      let mut answer = said.whole(link.time_left(began), NOTHING).await;
      answer.text = cut(answer.text, LONGEST_ANSWER);
      Ok(answer)
    });
    Ok(Plan { needs, act })
  }
}

const NOTHING: &str = "The tool gave no output.";

/// What a server has said, put together for the model.
#[derive(Default)]
pub struct Said(Vec<Piece>);

enum Piece {
  Text(String),
  /// Not unpacked yet. `what` is such as "An image of the type `image/png`".
  Image {
    what: String,
    bytes: Vec<u8>,
  },
}

impl Said {
  /// Does this on a thread that may block, for an answer can be many megabytes. The error is for the model.
  pub async fn gather(work: impl FnOnce(&mut Self) + Send + 'static) -> Result<Self, String> {
    let gathered = spawn_blocking(move || {
      let mut said = Self::default();
      work(&mut said);
      said
    });
    let broken = "The server answered with something broken, which cannot be shown.";
    gathered.await.map_err(|_| broken.into())
  }

  fn answer(&mut self, answer: CallToolResult, server: &str) {
    for block in answer.content {
      self.block(block, server);
    }
    if let Some(structured) = answer.structured_content
      && !self.has(&structured)
    {
      self.text(serde_json::to_string_pretty(&structured).unwrap_or_default());
    }
  }

  pub fn text(&mut self, text: String) {
    if !text.trim().is_empty() {
      self.0.push(Piece::Text(text));
    }
  }

  fn block(&mut self, block: ContentBlock, server: &str) {
    match block {
      ContentBlock::Text(text) => self.text(text.text),
      ContentBlock::Image(image) => self.binary("An image", Some(&image.mime_type), &image.data),
      ContentBlock::Audio(audio) => self.text(format!(
        "[A sound of the type `{}`, {}, which cannot be played.]",
        audio.mime_type,
        size(decoded(&audio.data).map_or(audio.data.len(), |bytes| bytes.len()))
      )),
      ContentBlock::Resource(document) => self.document(document.resource),
      ContentBlock::ResourceLink(link) => {
        let about = link
          .description
          .or(link.title)
          .map(|about| format!(": {}", sentence(&about)));
        self.text(format!(
          "[The document `{}` ({}){} `read_mcp_resource` with the server `{server}` reads it.]",
          link.uri,
          link.name,
          about.unwrap_or(".".into())
        ));
      }
      _ => self.text("[Something that cannot be shown.]".into()),
    }
  }

  pub fn document(&mut self, document: ResourceContents) {
    match document {
      ResourceContents::TextResourceContents { text, .. } => self.text(text),
      ResourceContents::BlobResourceContents {
        uri, mime_type, blob, ..
      } => self.binary(&format!("The document `{uri}`"), mime_type.as_deref(), &blob),
      _ => self.text("[A document that cannot be shown.]".into()),
    }
  }

  /// An image if it is one that a model can see, whatever the server calls it.
  fn binary(&mut self, what: &str, kind: Option<&str>, data: &str) {
    let of_kind = kind.map(|kind| format!(" of the type `{kind}`")).unwrap_or_default();
    let Some(bytes) = decoded(data) else {
      return self.text(format!("[{what}{of_kind}, which arrived broken.]"));
    };
    match picture::is_one(&bytes) {
      true => self.0.push(Piece::Image {
        what: format!("{what}{of_kind}"),
        bytes,
      }),
      false => self.text(format!(
        "[{what}{of_kind}, {}, which cannot be shown.]",
        size(bytes.len())
      )),
    }
  }

  /// Most servers also give the text of what they answer as JSON. Half an emoji is still written out there, and in
  /// `structured` it is U+FFFD already.
  fn has(&self, structured: &Value) -> bool {
    let is_it = |text: &str| halves::read::<Value>(text).is_ok_and(|text| text == *structured);
    self
      .0
      .iter()
      .any(|piece| matches!(piece, Piece::Text(text) if is_it(text)))
  }

  /// All of it, however long, with its images unpacked. `nothing` is what to say if there is none.
  ///
  /// `left` is for the images. When it is over, the text is still worth having: the server has done its work, and doing it
  /// again may harm. An image that waits for room is then given up. One that is being unpacked goes on to its end, but its
  /// share of the memory is taken for so long. So however many calls end like this, no more is unpacked at once than there
  /// is room for.
  pub async fn whole(self, left: Duration, nothing: &str) -> Answer {
    let stop = CancellationToken::new();
    let _stops = stop.clone().drop_guard();
    let mut over = pin!(sleep(left));
    let mut is_over = left.is_zero();
    let mut album = Album::default();
    let mut texts = Vec::new();
    for piece in self.0 {
      texts.push(match piece {
        Piece::Text(text) => text,
        Piece::Image { what, bytes } => match album.leaves_out(&what) {
          Some(words) => words,
          None if is_over => missing(&what),
          None => {
            let stop = stop.clone();
            let sees = spawn_blocking(move || picture::see(&bytes, &stop));
            tokio::select! {
              seen = sees => album.take(&what, seen.unwrap_or_else(|_| Err("it is broken".into()))),
              () = &mut over => {
                is_over = true;
                missing(&what)
              }
            }
          }
        },
      });
    }
    let text = match texts.is_empty() {
      true => nothing.to_owned(),
      false => texts.join("\n\n"),
    };
    Answer {
      text,
      images: album.images,
      ..Answer::default()
    }
  }

  /// For a call that has failed: its answer can hold no image.
  fn without_images(self) -> String {
    let all = self.0.len();
    let texts = self.0.into_iter().filter_map(|piece| match piece {
      Piece::Text(text) => Some(text),
      Piece::Image { .. } => None,
    });
    let texts: Vec<_> = texts.collect();
    let text = match texts.is_empty() {
      true => NOTHING.into(),
      false => cut(texts.join("\n\n"), LONGEST_ANSWER),
    };
    match texts.len() < all {
      true => format!("{text}\n\n[The call has failed, so its images are not shown.]"),
      false => text,
    }
  }
}

fn missing(what: &str) -> String {
  format!(
    "[{what} is missing: the server has done what it was asked, but the time for the call was over before this was \
     unpacked.]"
  )
}

/// `most` is in bytes.
pub fn cut(mut text: String, most: usize) -> String {
  let whole = text.len();
  if whole > most {
    text.truncate(text.floor_char_boundary(most));
    text.push_str(&format!(
      "\n\n[This is the first {} of {}. The rest is not shown; ask for less at once.]",
      size(most),
      size(whole)
    ));
  }
  text
}

fn size(bytes: usize) -> String {
  match bytes {
    0..1024 => format!("{bytes} bytes"),
    1024..1_048_576 => format!("{} KB", bytes / 1024),
    _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
  }
}

/// Not all write base64 in the same way: some break its lines, some leave out its end.
fn decoded(data: &str) -> Option<Vec<u8>> {
  let any_end = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
  let data: String = data.split_whitespace().collect();
  GeneralPurpose::new(&alphabet::STANDARD, any_end).decode(data).ok()
}

#[cfg(test)]
mod tests {
  use std::collections::HashSet;
  use std::time::{Duration, Instant};

  use tokio::runtime;

  use super::{LONGEST_ANSWER, LONGEST_NAME, Said, cut, names};
  use crate::tools::picture::all_room;

  const GIF: &str = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

  fn named(tools: &[(&str, &str)]) -> Vec<String> {
    names(tools).into_iter().map(Option::unwrap).collect()
  }

  #[test]
  fn servers_give_names_that_all_apis_take() {
    assert_eq!(LONGEST_NAME, 50);
    assert_eq!(
      named(&[
        ("github", "create_issue"),
        ("My Server", "notes.add"),
        ("1st", "a"),
        ("\u{fc}ber", "")
      ]),
      ["github__create_issue", "My_Server__notes_add", "_1st__a", "_ber__"]
    );
    let long = "a_tool_whose_name_says_all_that_it_does_and_more";
    for name in named(&[("server", long), ("s", &long.repeat(3)), (&"\u{1f600}".repeat(90), "x")]) {
      assert!(name.len() <= 50 && name.is_ascii(), "{name}");
    }
  }

  #[test]
  fn servers_never_give_a_name_twice() {
    let long = "l".repeat(60);
    let (one, other) = (format!("{long}1"), format!("{long}2"));
    let tools = [
      ("a", "b__c"),
      ("a__b", "c"),
      ("a b", "x"),
      ("a_b", "x"),
      ("s", &one),
      ("s", &other),
      ("alone", "x"),
    ];
    let names = named(&tools);
    let different: HashSet<_> = names.iter().collect();
    assert_eq!(different.len(), tools.len(), "{names:?}");
    assert_eq!(names[6], "alone__x");
    // None of two that are alike has the plain name, whatever their order.
    assert!(
      names[..4]
        .iter()
        .all(|name| !["a__b__c", "a_b__x"].contains(&name.as_str()))
    );
    let turned: Vec<_> = tools.iter().rev().copied().collect();
    assert_eq!(named(&turned).into_iter().rev().collect::<Vec<_>>(), names);
    // The same tool twice is one.
    assert_eq!(super::names(&[("s", "t"), ("s", "t")]), [Some("s__t".into()), None]);
  }

  #[tokio::test]
  async fn servers_give_the_text_when_there_is_no_time_for_the_images() {
    let said = |said: &mut Said| {
      said.text("Before.".into());
      said.binary("An image", Some("image/gif"), GIF);
      said.binary("The document `a:b`", None, GIF);
      said.text("After.".into());
    };
    let answer = Said::gather(said)
      .await
      .unwrap()
      .whole(Duration::ZERO, "Nothing.")
      .await;
    assert!(answer.images.is_empty());
    let missing = "is missing: the server has done what it was asked, but the time for the call was over before this was \
                   unpacked.]";
    assert_eq!(
      answer.text,
      format!("Before.\n\n[An image of the type `image/gif` {missing}\n\n[The document `a:b` {missing}\n\nAfter.")
    );

    let answer = Said::gather(said).await.unwrap();
    let answer = answer.whole(Duration::from_secs(20), "Nothing.").await;
    assert_eq!(answer.images.len(), 2);
    assert!(
      answer.text.contains("[Image 2: a GIF image of 1 x 1 pixels]"),
      "{}",
      answer.text
    );
  }

  #[test]
  fn servers_give_up_an_image_that_waits_when_the_call_is_over() {
    let runtime = runtime::Builder::new_current_thread().enable_time().build().unwrap();
    let room = runtime.block_on(all_room());
    let answer = runtime.block_on(async {
      let said = Said::gather(|said| said.binary("An image", None, GIF)).await.unwrap();
      said.whole(Duration::from_millis(200), "Nothing.").await
    });
    assert!(
      answer.text.starts_with("[An image is missing: the server has done"),
      "{}",
      answer.text
    );
    // This waits for the threads that still do something.
    let begin = Instant::now();
    runtime.shutdown_timeout(Duration::from_secs(20));
    assert!(begin.elapsed() < Duration::from_secs(10), "it waits for nobody");
    drop(room);
  }

  #[test]
  fn servers_cut_a_long_answer_between_two_letters() {
    let text = cut(format!("a{}", "\u{fc}".repeat(100_000)), LONGEST_ANSWER);
    assert!(text.starts_with("a\u{fc}"));
    assert!(text.ends_with("[This is the first 100 KB of 195 KB. The rest is not shown; ask for less at once.]"));
    assert_eq!(cut("short".into(), 5), "short");
  }
}
