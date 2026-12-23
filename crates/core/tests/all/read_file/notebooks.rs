//! Notebooks: what the model gets to see.

use std::fs;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use image::{ImageFormat, RgbImage};
use serde_json::{Value, json};

use super::pictures::{noise, packed};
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

/// What a program prints can end in the middle of one.
#[tokio::test]
async fn read_shows_a_notebook_with_half_an_emoji() {
  let printed = json!([{"output_type": "stream", "name": "stdout", "text": ["a <half>"]}]);
  let cut = notebook(json!([code("print(a)", printed)])).replace("<half>", "\\ud83d");
  let project = Project::with(&[("cut.ipynb", &cut)]);
  let shown = succeeds(project.read("cut.ipynb").await);
  assert!(shown.contains("[Output]\na \u{fffd}\n"), "{shown}");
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
  assert_eq!(said.matches("[An image left out: ").count(), 2, "{said}");
}

/// Each takes its time, whether it can be shown or not.
#[tokio::test]
async fn read_looks_at_no_more_than_twenty_images_of_a_notebook() {
  let whole = BASE64_STANDARD.decode(plot()).unwrap();
  let broken = BASE64_STANDARD.encode(&whole[..whole.len() / 2]);
  let output = json!({"output_type": "display_data", "data": {"image/png": broken}});
  let cell = code("a", vec![output; 8].into());
  let project = Project::with(&[("a.ipynb", &notebook(vec![cell; 7].into()))]);
  for (pages, shown) in [("1-", "1 to 2"), ("3-", "3 to 4"), ("5-", "5 to 6")] {
    let said = project
      .call("read_file", json!({"path": "a.ipynb", "pages": pages}))
      .await;
    let said = succeeds(said);
    assert_eq!(
      said.matches("[An image cannot be shown: it is broken (").count(),
      16,
      "{said}"
    );
    assert!(!said.contains("left out: "), "{said}");
    assert!(said.contains(&format!("[This is cell {shown} of 7. ")), "{said}");
  }
}

#[tokio::test]
async fn read_names_no_image_of_a_notebook_that_is_not_there() {
  let large = packed(noise(1250, 1000), ImageFormat::Png);
  assert!((3_700_000..3_932_160).contains(&large.len()), "{}", large.len());
  let output = json!({"output_type": "display_data", "data": {"image/png": BASE64_STANDARD.encode(large)}});
  let cells = json!([
    code("a", vec![output.clone(); 3].into()),
    code("b", vec![output; 1].into())
  ]);
  let project = Project::with(&[("a.ipynb", &notebook(cells))]);
  let answer = project.read("a.ipynb").await;
  assert_eq!(answer.images.len(), 2);
  let said = succeeds(answer);
  assert_eq!(said.matches("[Image ").count(), 2, "{said}");
  assert!(
    said.contains("[An image left out: of one answer 20 images are looked at, and 8 MB of them can be shown]"),
    "{said}"
  );
  assert!(!said.contains("longer than one answer"), "{said}");
  // The next cell comes whole in the next answer.
  assert!(said.contains("[This is cell 1 of 2. "), "{said}");
}

#[tokio::test]
async fn read_keeps_the_title_of_a_cell_short() {
  let long = "x".repeat(1_000_000);
  let mut cell = code("a", json!([]));
  cell["cell_type"] = json!(format!("raw\n{long}"));
  let language = json!({"language_info": {"name": long}});
  let book = json!({"cells": [cell, code("b", json!([]))], "metadata": language}).to_string();
  let project = Project::with(&[("a.ipynb", &book)]);
  let said = succeeds(project.read("a.ipynb").await);
  assert!(said.len() < 1000, "{}", said.len());
  assert!(said.starts_with("[Cell 1 of 2, rawxxx"), "{said}");
  assert!(said.contains("[Cell 2 of 2, code in xxx"), "{said}");
}

#[tokio::test]
async fn read_shows_what_a_cell_displays_and_not_only_what_it_is() {
  let named = |name: &str, data: Value| {
    let mut data = data;
    data["text/plain"] = json!([format!("<IPython.core.display.{name} object>")]);
    json!({"output_type": "display_data", "metadata": {}, "data": data})
  };
  let cells = json!([code(
    "show()",
    json!([
      named("Markdown", json!({"text/markdown": "**bold**"})),
      named("HTML", json!({"text/html": ["<b>", "loud</b>"]})),
      named("Latex", json!({"text/latex": "$x^2$"})),
      named("Image", json!({"image/png": plot()})),
      named("Javascript", json!({"application/javascript": "alert(1)"})),
      named("DisplayObject", json!({})),
      {"output_type": "execute_result", "data": {
        "text/plain": "<pandas.io.formats.style.Styler at 0x1f2a3b>", "text/html": "<table>7</table>",
      }},
      {"output_type": "execute_result", "data": {
        "text/plain": ["<folium.folium.Map object at 0x000001F2A3B4C5D0>"], "text/html": "<div>map</div>",
      }},
      {"output_type": "execute_result", "data": {"text/plain": "<shop.Cart at 0x1f2a3b>"}},
      {"output_type": "execute_result", "data": {"text/plain": "<Meeting at 0xCAFE bar>", "text/html": "no"}},
      {"output_type": "execute_result", "data": {"text/plain": "<b> object>\nof two lines", "text/html": "no"}},
    ])
  )]);
  let project = Project::with(&[("a.ipynb", &notebook(cells))]);
  let said = succeeds(project.read("a.ipynb").await);
  assert!(
    said.contains(
      "[Output]
**bold**
<b>loud</b>
$x^2$
[Image 1: a PNG image of 6 x 4 pixels]
<IPython.core.display.Javascript object>
[Not shown: application/javascript]
<IPython.core.display.DisplayObject object>
<table>7</table>
<div>map</div>
<shop.Cart at 0x1f2a3b>
<Meeting at 0xCAFE bar>
<b> object>
of two lines
"
    ),
    "{said}"
  );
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
  assert!(succeeds(bad).contains("[An image cannot be shown: it is broken, or neither PNG"));

  fs::write(project.path("marked.ipynb"), format!("\u{feff}{}", notebook(json!([])))).unwrap();
  succeeds(project.read("marked.ipynb").await);
}
