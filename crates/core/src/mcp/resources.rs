//! `list_mcp_resources` and `read_mcp_resource`.

use std::num::NonZeroUsize;
use std::sync::Arc;

use futures_util::future::join_all;
use rmcp::model::{PaginatedRequestParams, ReadResourceRequestParams, Resource, ResourceContents, ResourceTemplate};
use rmcp::service::ServiceError;
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::servers::{LONGEST_ANSWER, Link, Listed, Missing, Said, Servers, all_pages, cut, short};
use crate::tools::ToolDefinition;
use crate::tools::approval::Need;
use crate::tools::text::arguments;
use crate::tools::tool::{Act, Answer, Call, Plan, Tool};

const LIST: &str = "list_mcp_resources";
const READ: &str = "read_mcp_resource";
/// In bytes, of one list, shared by all servers that are in it.
const LONGEST_LIST: usize = 50 * 1024;
/// In bytes, of an address or the mark of a page. A piece of one is of no use, so a longer one is left out.
const LONGEST_ADDRESS: usize = 2 * 1024;

/// `list_mcp_resources`.
pub struct ListMcpResources(Arc<Servers>);

/// `read_mcp_resource`.
pub struct ReadMcpResource(Arc<Servers>);

impl ListMcpResources {
  pub fn new(servers: Arc<Servers>) -> Self {
    Self(servers)
  }
}

impl ReadMcpResource {
  pub fn new(servers: Arc<Servers>) -> Self {
    Self(servers)
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Listing {
  server: Option<String>,
  cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reading {
  server: String,
  uri: String,
  part: Option<NonZeroUsize>,
}

impl Tool for ListMcpResources {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: LIST.into(),
      description: format!(
        "Lists the documents, called resources, that the user's MCP servers offer: files, database schemas, tickets and \
         the like. Of each document it gives the URI, by which `{READ}` reads it, and what the server says about it. A \
         long list comes in pages; the answer then says how to get the next one."
      ),
      parameters: json!({
        "type": "object",
        "properties": {
          "server": {"type": "string", "description": "Only the documents of this server. Without it, those of all."},
          "cursor": {
            "type": "string",
            "description": "The next page of one server, as the answer before gave it. Needs `server`.",
          },
        },
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Listing { server, cursor } = arguments(call.arguments)?;
    if server.is_none() && cursor.is_some() {
      return Err("A cursor belongs to one server. Give the `server` as well.".into());
    }
    let page = cursor.as_deref().map(Page::read).transpose()?.unwrap_or_default();
    let only_one = server.is_some();
    let links = match server {
      Some(server) => vec![self.0.connected(&server)?],
      None => self.0.with_documents(),
    };
    let needs = links.iter().map(|link| Need::ServerResource {
      server: link.set_up(),
      uri: None,
    });
    Ok(Plan {
      needs: needs.collect(),
      act: Act::run(async move {
        let room = LONGEST_LIST / links.len().max(1);
        let lists = join_all(links.iter().map(|link| list(link, &page, room))).await;
        if only_one {
          return lists.into_iter().collect::<Result<String, _>>().map(Answer::from);
        }
        if lists.is_empty() {
          return Ok("None of the user's MCP servers that are connected has documents.".into());
        }
        // One that fails does not keep the others from the model.
        let lists = links.iter().zip(lists).map(|(link, list)| {
          let list = list.unwrap_or_else(|why| cut(why, room));
          format!("## {}\n\n{list}", link.name())
        });
        Ok(lists.collect::<Vec<_>>().join("\n\n").into())
      }),
    })
  }
}

/// Where a list goes on. A server has pages of its own, and some put everything on the first.
#[derive(Clone, Debug, Default, PartialEq)]
struct Page {
  /// So many of the server's page were shown already.
  shown: usize,
  /// `None` for the first one. An empty text is another one.
  cursor: Option<String>,
}

impl Page {
  fn read(cursor: &str) -> Result<Self, String> {
    let (shown, cursor) = match cursor.split_once(':') {
      Some((shown, cursor)) => (shown, Some(cursor.to_owned())),
      None => (cursor, None),
    };
    let shown = shown
      .parse()
      .map_err(|_| format!("This is no cursor that `{LIST}` has given. Leave it out to begin with the first page."))?;
    Ok(Self { shown, cursor })
  }

  fn write(&self) -> String {
    match &self.cursor {
      Some(cursor) => format!("{}:{cursor}", self.shown),
      None => self.shown.to_string(),
    }
  }
}

/// One page of a server's documents. The error is for the model.
async fn list(link: &Link, page: &Page, room: usize) -> Result<String, String> {
  let params = PaginatedRequestParams::default().with_cursor(page.cursor.clone());
  let is_first = *page == Page::default();
  let (told, templates) = link
    .ask(|connection| async move {
      let told = connection.service().list_resources(Some(params)).await?;
      if !is_first {
        return Ok((told, Listed::default()));
      }
      let templates = all_pages(10, |page| async {
        let page = connection.service().list_resource_templates(page).await?;
        Ok((page.resource_templates, page.next_cursor, page.meta))
      });
      match templates.await {
        Ok(templates) => Ok((told, templates)),
        // Many servers have documents and no templates, and do not know the question.
        Err(ServiceError::McpError(_)) => Ok((told, Listed::default())),
        Err(error) => Err(error),
      }
    })
    .await?;

  let missing = Missing::of(told.meta.as_ref());
  let missing_templates = templates.missing;
  let lines: Vec<_> = told.resources.iter().skip(page.shown).map(document).collect();
  // Only the first page has them, so there they get what the documents leave, and never too little.
  let templates: Vec<_> = templates.entries.iter().map(template).collect();
  let shown_templates = fitting(&templates, room.saturating_sub(length(&lines)).max(room / 4));
  let left = room.saturating_sub(length(&templates[..shown_templates]));
  // One always, or the list would never get past a line that is too long.
  let shown = fitting(&lines, left).max(1).min(lines.len());
  let is_whole = shown == lines.len();
  let next = if !is_whole {
    Some(Page {
      shown: page.shown + shown,
      cursor: page.cursor.clone(),
    })
  } else {
    told.next_cursor.map(|cursor| Page {
      shown: 0,
      cursor: Some(cursor),
    })
  };

  let mut parts = Vec::new();
  if !lines.is_empty() {
    parts.push(lines[..shown].join("\n"));
  } else if missing == Missing::default() && next.is_none() {
    parts.push(match is_first {
      true => "It has no documents.".into(),
      false => "There are no more documents.".into(),
    });
  }
  if !templates.is_empty() {
    let mut text = "These addresses have to be filled in first:\n".to_owned();
    text.push_str(&templates[..shown_templates].join("\n"));
    if templates.len() > shown_templates {
      text.push_str(&format!("\n[There are {} more.]", templates.len() - shown_templates));
    }
    parts.push(text);
  }
  // Once for a page of the server, however many we make of it.
  if page.shown == 0 || lines.is_empty() {
    parts.extend(left_out(missing.entries, missing_templates.entries));
  }
  let ends = |what: &str| {
    format!(
      "[There are more{what}, but the list ends here. A value that the user keeps secret is in the server's cursor for \
       the next page.]"
    )
  };
  if missing_templates.pages {
    parts.push(ends(" addresses to fill in"));
  }
  if missing.pages && is_whole {
    parts.push(ends(""));
  }
  if let Some(cursor) = next.map(|next| next.write()) {
    let server = json!(link.name());
    parts.push(match cursor.len() > LONGEST_ADDRESS {
      true => "[There are more, but the server's cursor for the next page is too long to be given.]".to_owned(),
      false => format!(
        "[There are more. For the next page call `{LIST}` with the server {server} and the cursor {}.]",
        json!(cursor)
      ),
    });
  }
  Ok(parts.join("\n\n"))
}

/// What the server has and the model does not get to know.
fn left_out(documents: usize, templates: usize) -> Option<String> {
  let counted = |many: usize, one: &str, several: &str| match many {
    0 => None,
    1 => Some(format!("1 {one}")),
    _ => Some(format!("{many} {several}")),
  };
  let documents = counted(documents, "document", "documents");
  let templates = counted(templates, "address to fill in", "addresses to fill in");
  let all: Vec<_> = documents.into_iter().chain(templates).collect();
  let why = "A value that the user keeps secret is in the address.";
  (!all.is_empty()).then(|| format!("[Left out: {}. {why}]", all.join(" and ")))
}

/// How many of these lines have room, counted from the first.
fn fitting(lines: &[String], room: usize) -> usize {
  let mut left = room;
  let fits = |line: &&String| {
    let fits = line.len() < left;
    left = left.saturating_sub(line.len() + 1);
    fits
  };
  lines.iter().take_while(fits).count()
}

fn length(lines: &[String]) -> usize {
  lines.iter().map(|line| line.len() + 1).sum()
}

fn document(document: &Resource) -> String {
  let title = document.title.as_deref().unwrap_or(&document.name);
  let kind = document.mime_type.as_deref();
  line(&document.uri, title, kind, document.description.as_deref())
}

fn template(template: &ResourceTemplate) -> String {
  let title = template.title.as_deref().unwrap_or(&template.name);
  let kind = template.mime_type.as_deref();
  line(&template.uri_template, title, kind, template.description.as_deref())
}

fn line(uri: &str, title: &str, kind: Option<&str>, about: Option<&str>) -> String {
  let kind = kind.map(|kind| format!(" ({kind})")).unwrap_or_default();
  let about = about.filter(|about| !about.trim().is_empty() && *about != title);
  let about = about.map(|about| format!(": {about}")).unwrap_or_default();
  // Each on one line, whatever the server wrote.
  let said = short(&format!("{title}{kind}{about}"));
  match uri.len() > LONGEST_ADDRESS {
    true => format!("- {said} [Its address is too long to be given.]"),
    false => format!("- `{uri}` {said}"),
  }
}

impl Tool for ReadMcpResource {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: READ.into(),
      description: format!(
        "Reads one document, called a resource, of one of the user's MCP servers. `{LIST}` tells which there are. An image \
         comes as an image. A text of over {} KB comes in parts; the answer then says how many there are.",
        LONGEST_ANSWER / 1024
      ),
      parameters: json!({
        "type": "object",
        "properties": {
          "server": {"type": "string", "description": "The name of the server."},
          "uri": {"type": "string", "description": "The URI of the document, as the server gives it."},
          "part": {"type": "integer", "minimum": 1, "description": "Which part of a long text, counted from 1."},
        },
        "required": ["server", "uri"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Reading { server, uri, part } = arguments(call.arguments)?;
    let link = self.0.connected(&server)?;
    Ok(Plan {
      needs: vec![Need::ServerResource {
        server: link.set_up(),
        uri: Some(uri.clone()),
      }],
      act: Act::run(async move {
        let request = ReadResourceRequestParams::new(uri);
        let began = Instant::now();
        let read = link
          .ask(|connection| async move { connection.service().read_resource(request).await })
          .await?;
        let said = Said::gather(move |said| {
          let several = read.contents.len() > 1;
          for document in read.contents {
            if let ResourceContents::TextResourceContents { uri, .. } = &document
              && several
            {
              said.text(format!("`{uri}`:"));
            }
            said.document(document);
          }
        });
        let mut answer = said.await?.whole(link.time_left(began), "The document is empty.").await;
        answer.text = of_it(answer.text, part.map_or(1, NonZeroUsize::get))?;
        Ok(answer)
      }),
    })
  }
}

/// One part of a text, counted from 1. The error is for the model.
fn of_it(text: String, part: usize) -> Result<String, String> {
  if text.len() <= LONGEST_ANSWER && part == 1 {
    return Ok(text);
  }
  let mut parts = Vec::new();
  let mut rest = text.as_str();
  while !rest.is_empty() {
    let most = &rest[..rest.floor_char_boundary(LONGEST_ANSWER)];
    // At the end of a line, if there is one that is not far back.
    let line = most
      .rfind('\n')
      .map(|end| end + 1)
      .filter(|end| *end > LONGEST_ANSWER / 2);
    let end = match rest.len() > most.len() {
      true => line.unwrap_or(most.len()),
      false => rest.len(),
    };
    let (this, after) = rest.split_at(end);
    parts.push(this);
    rest = after;
  }
  let several = parts.len();
  let Some(this) = parts.get(part - 1) else {
    return Err(match several {
      1 => "The document has only one part. Read it without `part`.".into(),
      _ => format!("The document has only {several} parts."),
    });
  };
  Ok(match part < several {
    true => format!(
      "{this}\n\n[This is part {part} of {several}. For the next one, give part {}.]",
      part + 1
    ),
    false => format!("{this}\n\n[This is the last of {several} parts.]"),
  })
}

#[cfg(test)]
mod tests {
  use super::{LONGEST_ANSWER, Page, line, of_it};

  #[test]
  fn servers_give_a_long_document_in_parts() {
    let whole = "a line of \u{fc}ber\n".repeat(20_000);
    let mut read = String::new();
    for part in 1.. {
      let text = of_it(whole.clone(), part).unwrap();
      let (this, note) = text.rsplit_once("\n\n[").unwrap();
      assert!(this.len() <= LONGEST_ANSWER && this.ends_with('\n'));
      read.push_str(this);
      if note.starts_with("This is the last of 4 parts") {
        break;
      }
      assert!(note.ends_with(&format!("give part {}.]", part + 1)));
    }
    assert!(read == whole);

    // Without a line's end it is cut between two letters.
    assert!(of_it("\u{fc}".repeat(LONGEST_ANSWER), 2).unwrap().starts_with('\u{fc}'));
    assert_eq!(of_it("short".into(), 1).as_deref(), Ok("short"));
    assert!(of_it("short".into(), 2).unwrap_err().contains("only one part"));
    assert!(of_it(whole, 9).unwrap_err().contains("only 4 parts"));
  }

  #[test]
  fn servers_find_the_next_page_again() {
    for (shown, cursor) in [(0, None), (7, None), (0, Some("")), (12, Some("a:b"))] {
      let page = Page {
        shown,
        cursor: cursor.map(str::to_owned),
      };
      assert_eq!(Page::read(&page.write()).as_ref(), Ok(&page));
    }
    assert!(Page::read("eyJhIjoxfQ==").is_err());
  }

  #[test]
  fn servers_put_each_document_on_one_line() {
    let long = line("file:///a", "a", Some("text/plain"), Some("two\n  lines"));
    assert_eq!(long, "- `file:///a` a (text/plain): two lines");
    assert_eq!(line("file:///a", "a", None, Some("a")), "- `file:///a` a");
    let long = line("file:///a", "a", None, Some(&"word ".repeat(1_000_000)));
    assert!(long.starts_with("- `file:///a` a: word word") && long.ends_with(" ..."));
    assert!(long.len() < 400);
    assert_eq!(
      line(&"a".repeat(3000), "a", None, None),
      "- a [Its address is too long to be given.]"
    );
  }
}
