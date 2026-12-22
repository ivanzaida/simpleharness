//! PDFs written by hand, so that each can be wrong in its own way.

/// A PDF of these objects. They are numbered from 1, and the first is the catalog.
pub fn pdf(objects: &[String]) -> Vec<u8> {
  let mut pdf = "%PDF-1.5\n".to_owned();
  let mut places = String::new();
  for (index, object) in objects.iter().enumerate() {
    places += &format!("{:010} 00000 n \n", pdf.len());
    pdf += &format!("{} 0 obj\n{object}\nendobj\n", index + 1);
  }
  let (size, start) = (objects.len() + 1, pdf.len());
  pdf += &format!("xref\n0 {size}\n0000000000 65535 f \n{places}");
  pdf += &format!("trailer\n<</Root 1 0 R /Size {size}>>\nstartxref\n{start}\n%%EOF\n");
  pdf.into_bytes()
}

/// An object with something to draw in it.
pub fn drawing(about: &str, commands: &str) -> String {
  format!(
    "<<{about} /Length {}>>\nstream\n{commands}\nendstream",
    commands.len() + 1
  )
}

/// The objects of a PDF whose pages draw this. `drawings` are what they can draw by the names `/X1`, `/X2` and so on, and
/// so can each of these.
pub fn pages(pages: &[&str], drawings: &[&str]) -> Vec<String> {
  let first = 4 + drawings.len();
  let kids: Vec<_> = (0..pages.len())
    .map(|index| format!("{} 0 R", first + 2 * index))
    .collect();
  let names: Vec<_> = (1..=drawings.len())
    .map(|number| format!("/X{number} {} 0 R", number + 3))
    .collect();
  let mut objects = vec![
    "<</Type /Catalog /Pages 2 0 R>>".to_owned(),
    format!(
      "<</Type /Pages /Count {} /Kids [{}] /MediaBox [0 0 600 800] /Resources <</Font <</F 3 0 R>> /XObject <<{}>>>>>>",
      pages.len(),
      kids.join(" "),
      names.join(" ")
    ),
    "<</Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding>>".to_owned(),
  ];
  objects.extend(
    drawings
      .iter()
      .map(|commands| drawing("/Type /XObject /Subtype /Form", commands)),
  );
  for (index, commands) in pages.iter().enumerate() {
    let contents = first + 2 * index + 1;
    objects.push(format!("<</Type /Page /Parent 2 0 R /Contents {contents} 0 R>>"));
    objects.push(drawing("", commands));
  }
  objects
}

/// The commands that write these lines.
pub fn text(lines: &[&str]) -> String {
  let lines: Vec<_> = lines.iter().map(|line| format!("({line}) Tj 0 -14 Td")).collect();
  format!("BT /F 12 Tf 50 700 Td {} ET", lines.join(" "))
}
