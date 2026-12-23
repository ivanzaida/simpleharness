#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
  pub question: String,
  pub said: Option<String>,
}
