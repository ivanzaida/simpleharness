use lurq_browser::WebPage;
use lurq_browser::agent::Tool;
use serde::Deserialize;
use serde_json::{Value, json};
use simpleharness_link::turn::Image;
use tokio::time::timeout;

use super::{
  Arc, Arrivals, HEARS, HIGHEST, Hands, Inside, NotDone, SECRETS, SILENCE, Spot, WIDEST, WORLD, between_two_documents,
  failed_in_the_page, is_told, words,
};

pub const TOOLS: [Tool; 4] = [Tool::Click, Tool::Type, Tool::Key, Tool::Cdp];
pub const CONTROL_OR_META: &str = "Control";

/// Edge is asked by its DevTools protocol.
pub struct Eye(WebPage);

impl Eye {
  pub fn of(page: &WebPage, _arrivals: &Arrivals) -> Self {
    Self(page.clone())
  }
}

impl Inside {
  pub fn watches_from_the_start(&self) {
    let script = json!({"source": SECRETS, "worldName": WORLD, "runImmediately": true});
    drop(self.0.eye.0.cdp("Page.addScriptToEvaluateOnNewDocument", script));
  }

  /// `follows_documents` tells of each.
  pub fn has_another_document(&self) {}

  async fn cdp(&self, method: &str, params: Value) -> Result<Value, NotDone> {
    match timeout(SILENCE, self.0.eye.0.cdp(method, params)).await {
      Err(_) => Err(NotDone::Never(words::NO_ANSWER.into())),
      Ok(Err(_)) => Err(between_two_documents()),
      Ok(Ok(said)) => Ok(said),
    }
  }

  async fn world(&self) -> Result<Value, NotDone> {
    let mut tree = self.cdp("Page.getFrameTree", json!({})).await?;
    let world = json!({"frameId": tree["frameTree"]["frame"]["id"].take(), "worldName": WORLD});
    let mut world = self.cdp("Page.createIsolatedWorld", world).await?;
    Ok(world["executionContextId"].take())
  }

  async fn evaluation(&self, call: &str) -> Result<Value, NotDone> {
    Ok(json!({
      "expression": self.script(call),
      "contextId": self.world().await?,
      "returnByValue": true,
      "awaitPromise": true,
    }))
  }

  pub(super) async fn evaluates(&self, call: &str) -> Result<Value, NotDone> {
    let evaluation = self.evaluation(call).await?;
    given(self.cdp("Runtime.evaluate", evaluation).await?)
  }

  pub(super) async fn evaluates_unless_the_person_is_there(&self, call: &str) -> Result<Value, NotDone> {
    let evaluation = self.evaluation(call).await?;
    let args = json!({"method": "Runtime.evaluate", "params": evaluation});
    given(self.by_the_desk(Tool::Cdp, args).await?)
  }

  pub(super) async fn scrolls(&self, Spot { at: (x, y), .. }: Spot, (right, down): (f64, f64)) -> Result<(), NotDone> {
    let turn = json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": right, "deltaY": down});
    let args = json!({"method": "Input.dispatchMouseEvent", "params": turn});
    self.by_the_desk(Tool::Cdp, args).await.map(drop)
  }

  /// Of the part of the page, or of what is in sight. With whether something of it was cut off.
  pub(super) async fn takes(&self, part: Option<&Value>, ratio: f64) -> Result<(Image, bool), NotDone> {
    let metrics = self.cdp("Page.getLayoutMetrics", json!({})).await?;
    let seen = &metrics["cssVisualViewport"];
    let of = |value: &Value, name: &str| value[name].as_f64().unwrap_or_default();
    let (x, y, width, height) = match part {
      Some(part) => (of(part, "x"), of(part, "y"), of(part, "width"), of(part, "height")),
      None => (
        of(seen, "pageX"),
        of(seen, "pageY"),
        of(seen, "clientWidth"),
        of(seen, "clientHeight"),
      ),
    };
    let clip = json!({
      "x": x, "y": y, "width": width.clamp(1.0, WIDEST), "height": height.clamp(1.0, HIGHEST), "scale": 1.0 / ratio,
    });
    let take = json!({"format": "png", "clip": clip, "captureBeyondViewport": part.is_some()});
    let mut taken = self.cdp("Page.captureScreenshot", take).await?;
    let picture = json!({"media_type": "image/png", "bytes": taken["data"].take()});
    let picture = Image::deserialize(picture).map_err(|_| NotDone::Never(words::NOT_UNDERSTOOD.into()))?;
    Ok((picture, height > HIGHEST || width > WIDEST))
  }
}

fn given(mut ran: Value) -> Result<Value, NotDone> {
  match ran.get("exceptionDetails") {
    Some(_) => Err(failed_in_the_page()),
    None => Ok(ran["result"]["value"].take()),
  }
}

pub fn listens(page: &WebPage, hands: &Arc<Hands>) {
  let hands = hands.clone();
  page.on_cdp("Runtime.bindingCalled", move |said| {
    if let Some(told) = said["payload"].as_str().filter(|_| said["name"] == HEARS) {
      is_told(&hands, told);
    }
  });
}

/// It says so where nothing of ours has run in another document of the page. What a page hears may not hold the page, or it would
/// never end, so it is asked for each time.
pub fn follows_documents(
  page: &WebPage,
  if_it_is_there: impl Fn() -> Option<WebPage> + Clone + Send + 'static,
  nothing_watches: impl Fn() + Clone + Send + 'static,
) {
  for event in ["Page.frameNavigated", "Page.frameAttached"] {
    let (if_it_is_there, nothing_watches) = (if_it_is_there.clone(), nothing_watches.clone());
    page.on_cdp(event, move |said| {
      let is_another_page = said["frame"].is_object() && !said["frame"]["parentId"].is_string();
      let frame = said["frame"]["id"].as_str().or(said["frameId"].as_str());
      if let (Some(frame), Some(page)) = (frame, if_it_is_there()) {
        let nothing_watches = nothing_watches.clone();
        hears_what_is_typed(&page, frame, move || {
          // In a frame that is still empty nothing has run yet.
          if is_another_page {
            nothing_watches();
          }
        });
      }
    });
  }
}

fn hears_what_is_typed(page: &WebPage, frame: &str, nothing_watches: impl FnOnce() + Send + 'static) {
  let (of, world) = (page.clone(), json!({"frameId": frame, "worldName": WORLD}));
  page.cdp("Page.createIsolatedWorld", world).then(move |made| {
    let Ok(mut made) = made else { return };
    let context = made["executionContextId"].take();
    drop(of.cdp(
      "Runtime.addBinding",
      json!({"name": HEARS, "executionContextId": context}),
    ));
    let again = json!({
      "expression": "globalThis.secrets?.tellsAgain(), !globalThis.secrets",
      "contextId": context,
      "returnByValue": true,
    });
    of.cdp("Runtime.evaluate", again).then(move |said| {
      if said.is_ok_and(|said| said["result"]["value"] == true) {
        nothing_watches();
      }
    });
  });
}
