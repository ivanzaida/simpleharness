//! PDFs: what the model gets to read. Reading them takes the program `simpleharness-pdf`, which cargo builds for these
//! tests. The one that takes too long is in `pdf.rs` itself, where the time can be set.

use std::fs;

use pdf_extract::encryption::{EncryptionState, EncryptionVersion, Permissions};
use pdf_extract::{Document, Object, Stream, StringFormat};
use serde_json::json;
use simpleharness_core::tools::ToolAnswer;

use super::made::{drawing, pages, pdf, text};
use crate::support::project::{Project, refused, succeeds};

async fn read(objects: &[String]) -> ToolAnswer {
  read_bytes(&pdf(objects)).await
}

async fn read_bytes(pdf: &[u8]) -> ToolAnswer {
  let project = Project::new();
  fs::write(project.path("a.pdf"), pdf).unwrap();
  project.read("a.pdf").await
}

#[tokio::test]
async fn read_gives_the_pages_of_a_pdf() {
  let project = Project::new();
  let contents = [text(&["Invoice 7", "caf\\351"]), text(&["two"]), text(&["three"])];
  let contents: Vec<_> = contents.iter().map(String::as_str).collect();
  // Known by what is in it.
  fs::write(project.path("invoice.txt"), pdf(&pages(&contents, &[]))).unwrap();
  let read = |pages: &str| project.call("read_file", json!({"path": "invoice.txt", "pages": pages}));

  let all = "[Page 1 of 3]\nInvoice 7\ncafé\n\n[Page 2 of 3]\ntwo\n\n[Page 3 of 3]\nthree\n\n";
  assert_eq!(succeeds(project.read("invoice.txt").await), all);
  assert_eq!(succeeds(read("1-9").await), all);
  assert_eq!(
    succeeds(read("2-").await),
    "[Page 2 of 3]\ntwo\n\n[Page 3 of 3]\nthree\n\n"
  );
  assert_eq!(
    succeeds(read("2").await),
    "[Page 2 of 3]\ntwo\n\n[This is page 2 of 3. To read on, call `read_file` with pages \"3-\".]\n"
  );
  refused(read("4").await, "`invoice.txt` has 3 pages. Choose among those");
  let lines = project
    .call("read_file", json!({"path": "invoice.txt", "offset": 1}))
    .await;
  refused(lines, "Choose with `pages` instead of `offset` and `limit`");
  refused(project.edit("invoice.txt", "two", "2").await, "You have not read");
}

#[tokio::test]
async fn read_keeps_a_pdf_to_the_limits() {
  let lines = |count: usize| text(&vec!["line"; count]);
  let contents = [lines(900), lines(900), lines(900), lines(2500)];
  let contents: Vec<_> = contents.iter().map(String::as_str).collect();
  let project = Project::new();
  fs::write(project.path("a.pdf"), pdf(&pages(&contents, &[]))).unwrap();
  let first = succeeds(project.read("a.pdf").await);
  assert_eq!(first.matches("line\n").count(), 1800);
  assert!(first.ends_with("[This is page 1 to 2 of 4. To read on, call `read_file` with pages \"3-\".]\n"));
  let last = succeeds(project.call("read_file", json!({"path": "a.pdf", "pages": "4"})).await);
  assert_eq!(last.matches("line\n").count(), 1998);
  assert!(last.ends_with("this is its beginning. The tools cannot show the rest of it.]\n\n"));

  let long = "x".repeat(100_000);
  let wide = succeeds(read(&pages(&[&text(&[&long, &long, &long])], &[])).await);
  assert!(wide.len() < 256 * 1024 + 300, "{}", wide.len());
  assert!(wide.contains("longer than one answer"));
}

#[tokio::test]
async fn read_says_that_a_pdf_is_a_scan() {
  // What is in an image looks like commands to draw text, and is none.
  let mut objects = pages(&["/X1 Do", "/X1 Do"], &[""]);
  objects[3] = drawing("/Subtype /Image /Width 9 /Height 9", &text(&["not a text of the page"]));
  let scan = succeeds(read(&objects).await);
  assert!(
    scan.starts_with("`a.pdf` has no text on page 1 to 2 of 2: it is a scan, or"),
    "{scan}"
  );
  assert!(!scan.contains("not a text"), "{scan}");

  // One page that is broken does not make a scan a broken file.
  let mut objects = pages(&["/X1 Do", "/None Do", "/X1 Do"], &[""]);
  objects[3] = drawing("/Subtype /Image /Width 9 /Height 9", "");
  let scan = succeeds(read(&objects).await);
  assert!(
    scan.starts_with("`a.pdf` has no text on page 1 to 3 of 3: it is a scan, or"),
    "{scan}"
  );
  assert!(
    scan.ends_with(" On page 2 something is broken and cannot be read."),
    "{scan}"
  );

  let mixed = pages(&[&text(&["one"]), "/X1 Do"], &[""]);
  assert_eq!(
    succeeds(read(&mixed).await),
    "[Page 1 of 2]\none\n\n[Page 2 of 2]\n[This page has no text. It may be a scan.]\n\n"
  );
}

#[tokio::test]
async fn read_refuses_a_pdf_that_is_broken() {
  let whole = pdf(&pages(&[&text(&["one"])], &[]));
  refused(
    read_bytes(b"%PDF-1.7\n").await,
    "`a.pdf` cannot be read: it is broken (",
  );
  refused(read_bytes(&whole[..whole.len() / 2]).await, "it is broken (");
  refused(read(&pages(&[], &[])).await, "it is broken, for it has no pages");
  // The page draws with a font and a form that are not there.
  let page = pages(&["BT /None 12 Tf (one) Tj ET"], &[]);
  refused(read(&page).await, "none of these pages can be read");
}

#[tokio::test]
async fn read_gives_what_can_be_read_of_a_broken_pdf() {
  let half = format!("{} /None Do", text(&["half"]));
  let contents = [&text(&["one"]), "/None Do", &half, &text(&["four"])];
  assert_eq!(
    succeeds(read(&pages(&contents, &[])).await),
    "[Page 1 of 4]\none\n\n\
     [Page 2 of 4]\n[This page is broken and cannot be read.]\n\n\
     [Page 3 of 4]\nhalf\n[The rest of this page is broken and cannot be read.]\n\n\
     [Page 4 of 4]\nfour\n\n"
  );
}

#[tokio::test]
async fn read_survives_a_pdf_that_ends_its_reader() {
  // The first drawing contains itself.
  let endless = pages(&[&text(&["one"]), "/X1 Do", &text(&["three"])], &["/X1 Do"]);
  let project = Project::new();
  fs::write(project.path("a.pdf"), pdf(&endless)).unwrap();
  assert_eq!(
    succeeds(project.read("a.pdf").await),
    "[Page 1 of 3]\none\n\n\
     [Page 2 cannot be read: it is broken, and broke the program that reads PDFs.]\n\
     [This is page 1 of 3. To read on, call `read_file` with pages \"3-\".]\n"
  );
  let page = |page: &str| project.call("read_file", json!({"path": "a.pdf", "pages": page}));
  refused(page("2").await, "Page 2 of `a.pdf` cannot be read: it is broken");
  assert_eq!(succeeds(page("3").await), "[Page 3 of 3]\nthree\n\n");

  // The pages are above themselves, and none says how large it is.
  let mut above = pages(&[&text(&["one"])], &[]);
  above[1] = "<</Type /Pages /Count 1 /Kids [4 0 R] /Parent 2 0 R>>".into();
  refused(read(&above).await, "cannot be read: it is broken");
}

#[tokio::test]
async fn read_survives_a_pdf_that_unpacks_to_too_much() {
  let mut nothing = Stream::new(Default::default(), vec![b' '; 100_000_000]);
  nothing.compress().unwrap();
  let packed = nothing.content.clone();
  nothing.set_plain_content(packed);
  nothing.compress().unwrap();
  let filters = vec![Object::from("FlateDecode"), Object::from("FlateDecode")];
  nothing.dict.set("Filter", filters);
  // A page draws it from as many pieces as it likes, and all of them are put together first.
  let mut document = Document::load_mem(&pdf(&pages(&["", &text(&["two"])], &[]))).unwrap();
  let piece = document.add_object(nothing);
  let page = document.get_pages()[&1];
  let pieces = vec![Object::Reference(piece); 40];
  let page = document.get_object_mut(page).unwrap().as_dict_mut().unwrap();
  page.set("Contents", pieces);
  let mut bytes = Vec::new();
  document.save_to(&mut bytes).unwrap();
  assert!(bytes.len() < 10_000, "{}", bytes.len());
  refused(
    read_bytes(&bytes).await,
    "Page 1 of `a.pdf` cannot be read: it is broken",
  );
}

#[tokio::test]
async fn read_refuses_a_locked_pdf_and_opens_one_that_only_looks_locked() {
  let locked = |password: &str| {
    let mut document = Document::load_mem(&pdf(&pages(&[&text(&["secret"])], &[]))).unwrap();
    let id = Object::String(b"0123456789abcdef".to_vec(), StringFormat::Literal);
    document.trailer.set("ID", vec![id.clone(), id]);
    let version = EncryptionVersion::V2 {
      document: &document,
      owner_password: "owner",
      user_password: password,
      key_length: 128,
      permissions: Permissions::all(),
    };
    let state = EncryptionState::try_from(version).unwrap();
    document.encrypt(&state).unwrap();
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
  };
  refused(
    read_bytes(&locked("user")).await,
    "`a.pdf` cannot be read: it is locked with a password",
  );
  assert_eq!(succeeds(read_bytes(&locked("")).await), "[Page 1 of 1]\nsecret\n\n");
}
