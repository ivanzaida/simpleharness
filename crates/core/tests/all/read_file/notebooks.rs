//! Notebooks: what the model gets to see.

use std::fs;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use image::{ImageFormat, RgbImage};
use serde_json::{Value, json};

use crate::support::project::{Project, refused, succeeds};

fn notebook(cells: Value) -> String {
  let language = json!({"language_info": {"name": "python", "version": "3.13"}});
  json!({"cells": cells, "metadata": language, "nbformat": 4, "nbformat_minor": 5}).to_string()
}

fn code(source: &str, outputs: Value) -> Value {
  json!({"cell_type": "code", "execution_count": 7, "metadata": {}, "source": source, "outputs": outputs})
}

fn plot() -> String {
  let mut plot = std::io::Cursor::new(Vec::new());
  RgbImage::new(6, 4).write_to(&mut plot, ImageFormat::Png).unwrap();
  BASE64_STANDARD.encode(plot.into_inner())
}

#[tokio::test]
async fn read_shows_a_notebook_as_its_cells() {
  let (one, two) = (plot(), plot());
  let (begin, end) = one.split_at(20);
  let cells = json!([
    {"cell_type": "markdown", "metadata": {}, "source": ["# Sales\n", "![](attachment:a.png)"],
     "attachments": {"a.png": {"image/png": two}}},
    code("print('hi')\nplot()", json!([
      {"output_type": "stream", "name": "stdout", "text": ["hi\n", "there\n"]},
      {"output_type": "display_data", "metadata": {},
       "data": {"image/png": format!("{begin}\n{end}\n"), "text/plain": ["<Figure>"], "text/html": "<b>no</b>"}},
      {"output_type": "execute_result", "execution_count": 7, "metadata": {}, "data": {"application/json": {"a": 1}}},
      {"output_type": "display_data", "metadata": {}, "data": {"application/x-widget": {"id": "secret"}}},
      {"output_type": "something new", "field": 1},
    ])),
    code("1/0", json!([
      {"output_type": "error", "ename": "ZeroDivisionError", "evalue": "division by zero",
       "traceback": ["\u{1b}[0;31mZeroDivisionError\u{1b}[0m: division by zero"]},
      {"output_type": "error", "ename": "KeyError", "evalue": "'a'", "traceback": []},
    ])),
    {"cell_type": "code", "execution_count": null, "metadata": {}, "source": [], "outputs": []},
    {"cell_type": "raw", "source": "as it is"},
  ]);
  let project = Project::with(&[("Sales.IPYNB", &notebook(cells))]);
  let answer = project.read("Sales.IPYNB").await;
  assert_eq!(answer.images.len(), 2);
  assert!(answer.images.iter().all(|image| image.media_type == "image/png"));
  assert_eq!(
    succeeds(answer),
    "[Cell 1 of 5, markdown]
# Sales
![](attachment:a.png)
[Attached as a.png]
[Image 1: a PNG image of 6 x 4 pixels]

[Cell 2 of 5, code in python, run 7]
print('hi')
plot()
[Output]
hi
there
<Figure>
[Image 2: a PNG image of 6 x 4 pixels]
{\"a\":1}
[Not shown: application/x-widget]

[Cell 3 of 5, code in python, run 7]
1/0
[Output]
ZeroDivisionError: division by zero
KeyError: 'a'

[Cell 4 of 5, code in python]

[Cell 5 of 5, raw]
as it is

[The JSON around the cells is left out. Before you edit the file, read it as text: call `read_file` with offset 1.]
"
  );
}

#[tokio::test]
async fn read_lets_a_notebook_be_edited_only_after_its_text_was_read() {
  let project = Project::with(&[("a.ipynb", &notebook(json!([code("old", json!([]))])))]);
  succeeds(project.read("a.ipynb").await);
  refused(
    project.edit("a.ipynb", "old", "new").await,
    "You have not read `a.ipynb`",
  );
  let text = project
    .call("read_file", json!({"path": "a.ipynb", "limit": 2000}))
    .await;
  assert!(succeeds(text).starts_with("1\t{\"cells\":["));
  succeeds(project.edit("a.ipynb", "old", "new").await);
}

#[tokio::test]
async fn read_keeps_a_notebook_to_the_limits_and_goes_on_with_pages() {
  let long = "x\n".repeat(1500);
  let longer = "y\n".repeat(3000);
  let cells = json!([
    code("a", json!([])),
    code(&long, json!([])),
    code(&longer, json!([])),
    code("d", json!([]))
  ]);
  let project = Project::with(&[("a.ipynb", &notebook(cells))]);
  let read = |pages: &str| project.call("read_file", json!({"path": "a.ipynb", "pages": pages}));

  let first = succeeds(project.read("a.ipynb").await);
  assert_eq!(first.matches("[Cell ").count(), 2);
  assert!(
    first.ends_with("[This is cell 1 to 2 of 4. To read on, call `read_file` with pages \"3-\".]\n"),
    "{}",
    &first[first.len() - 300..]
  );
  let third = succeeds(read("3-").await);
  assert_eq!(third.matches("y\n").count(), 1998);
  assert!(third.contains("[This cell is longer than one answer can be, and this is its beginning. The rest is in the"));
  assert!(third.ends_with("[This is cell 3 of 4. To read on, call `read_file` with pages \"4-\".]\n"));
  let last = succeeds(read("4-9").await);
  assert!(last.starts_with("[Cell 4 of 4, code in python, run 7]\nd\n"), "{last}");
  assert!(!last.contains("To read on"), "{last}");
  refused(read("5").await, "`a.ipynb` has 4 cells");

  // Cells with nothing in them take their room too.
  let project = Project::with(&[("a.ipynb", &notebook(vec![code("", json!([])); 1100].into()))]);
  assert!(succeeds(project.read("a.ipynb").await).contains("[This is cell 1 to 999 of 1100."));
}

#[tokio::test]
async fn read_gives_no_more_than_twenty_images_of_a_notebook() {
  let outputs = |count: usize| {
    let output = json!({"output_type": "display_data", "data": {"image/png": plot()}});
    Value::from(vec![output; count])
  };
  let cells = json!([
    code("a", outputs(12)),
    code("b", outputs(8)),
    code("c", outputs(1)),
    code("d", outputs(22))
  ]);
  let project = Project::with(&[("a.ipynb", &notebook(cells))]);
  let answer = project.read("a.ipynb").await;
  assert_eq!(answer.images.len(), 20);
  let said = succeeds(answer);
  assert!(said.contains("[Image 20: "), "{said}");
  assert!(said.contains("cell 1 to 2 of 4"), "{said}");

  let alone = project
    .call("read_file", json!({"path": "a.ipynb", "pages": "4"}))
    .await;
  assert_eq!(alone.images.len(), 20);
  let said = succeeds(alone);
  assert_eq!(said.matches("[An image that is one too many").count(), 2, "{said}");
}

#[tokio::test]
async fn read_says_what_is_wrong_with_a_notebook() {
  let bad = json!([code(
    "a",
    json!([{"output_type": "display_data", "data": {"image/png": "no image"}}])
  )]);
  let project = Project::with(&[
    ("cut.ipynb", "{\"cells\": [{"),
    ("old.ipynb", "{\"worksheets\": [], \"nbformat\": 3}"),
    ("none.ipynb", &notebook(json!([]))),
    ("empty.ipynb", ""),
    ("bad.ipynb", &notebook(bad)),
  ]);
  for path in ["cut.ipynb", "old.ipynb"] {
    refused(
      project.read(path).await,
      "To see it as text, call `read_file` with offset 1.",
    );
  }
  assert_eq!(
    succeeds(project.read("none.ipynb").await),
    "`none.ipynb` is a notebook without cells."
  );
  assert_eq!(succeeds(project.read("empty.ipynb").await), "`empty.ipynb` is empty.");
  let long = format!("{{\"cells\": \"{}\"}}", "x".repeat(5000));
  fs::write(project.path("long.ipynb"), long).unwrap();
  let long = project.read("long.ipynb").await;
  assert!(long.text.len() < 500, "{}", long.text);
  refused(long, "cannot be shown as a notebook");
  let bad = project.read("bad.ipynb").await;
  assert!(bad.images.is_empty());
  assert!(succeeds(bad).contains("[An image that cannot be shown: it is broken, or neither PNG"));

  fs::write(project.path("marked.ipynb"), format!("\u{feff}{}", notebook(json!([])))).unwrap();
  succeeds(project.read("marked.ipynb").await);
}
