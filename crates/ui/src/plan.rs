#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanStep {
  pub words: String,
  pub state: PlanState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanState {
  Done,
  AtWork,
  ToCome,
  StoppedHere,
}
