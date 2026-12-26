use super::played::Played;
use super::*;
use crate::support::letters::{Told, to_the_end};

struct Fails(Vec<Image>);

impl Toolbox for Fails {
  fn definitions(&self) -> Vec<ToolDefinition> {
    Vec::new()
  }

  fn call<'a>(&'a self, _agent: &'a str, _call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    let answer = ToolAnswer {
      images: self.0.clone(),
      ..ToolAnswer::failed("It failed after this.")
    };
    Box::pin(async move { answer })
  }
}

#[tokio::test]
async fn claude_code_does_not_lose_the_pictures_of_what_failed() {
  for (images, is_marked) in [(Vec::new(), true), (vec![picture()], false)] {
    let mut claude = Played::new().await;
    let mut turn = crate::support::turn("Look at it.", claude.folder());
    turn.tools = Arc::new(Fails(images.clone()));
    let mut events = start(Arc::new(claude.agent()), turn, CancellationToken::new());
    claude.begins().await;
    claude.tells_of("toolu_1").await;
    let answer = read(claude.makes("toolu_1").await).await;
    assert_eq!(answer["result"]["isError"] == true, is_marked, "{answer}");
    let content = answer["result"]["content"].as_array().unwrap();
    assert_eq!(content[0]["text"], "It failed after this.");
    assert_eq!(content.len(), 1 + images.len(), "{answer}");

    claude.has_answer_marked("toolu_1", is_marked).await;
    claude.is_done().await;
    let (told, end) = to_the_end(&mut events).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(
      told.last(),
      Some(&Told::Step(result("toolu_1", ToolAnswer::failed("held"))))
    );
  }
}
