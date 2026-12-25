use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::time::{sleep, timeout};

use super::devtools::Devtools;

/// Of the page's own work, for on a busy computer the same press takes thirty times as long, and works no more.
const WORK_WITHOUT_END: Duration = Duration::from_secs(8);

#[derive(Clone, Copy)]
pub struct Patience {
  pub between_looks: Duration,
  /// For a page that waits without working, and for one that does not even get to say how much it has worked.
  pub longest: Duration,
}

impl Default for Patience {
  fn default() -> Self {
    Self {
      between_looks: Duration::from_millis(500),
      longest: Duration::from_secs(25),
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silence {
  Works,
  Waits(Duration),
}

/// Ends once nobody has to wait any longer for a page that owes an answer. `Performance` has to be enabled in it.
pub async fn is_too_long(devtools: Arc<Devtools>, session: String, patience: Patience) -> Silence {
  let works = async {
    let mut before = None::<Duration>;
    loop {
      sleep(patience.between_looks).await;
      let Some(worked) = worked(&devtools, &session).await else {
        continue;
      };
      // Another process that has taken over the page counts from its own beginning.
      let since = before.map_or(worked, |before| before.min(worked));
      before = Some(since);
      if worked - since >= WORK_WITHOUT_END {
        return;
      }
    }
  };
  match timeout(patience.longest, works).await {
    Ok(()) => Silence::Works,
    Err(_) => Silence::Waits(patience.longest),
  }
}

/// The browser lets this one in between two steps of a script that never lets go.
async fn worked(devtools: &Devtools, session: &str) -> Option<Duration> {
  let metrics = devtools
    .call(Some(session), "Performance.getMetrics", json!({}))
    .await
    .ok()?;
  let mut metrics = metrics["metrics"].as_array()?.iter();
  let of_thread = metrics.find(|metric| metric["name"] == "ThreadTime")?;
  Duration::try_from_secs_f64(of_thread["value"].as_f64()?).ok()
}

#[cfg(test)]
mod tests {
  use serde_json::Value;
  use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
  use tokio_util::task::AbortOnDropHandle;

  use super::*;

  const LONG: Duration = Duration::from_secs(60);

  /// Gives the next of `seconds` with each answer, and none after the last.
  fn page(seconds: Vec<f64>) -> (Arc<Devtools>, AbortOnDropHandle<DuplexStream>) {
    let ((to, hears), (mut says, from)) = (tokio::io::duplex(4096), tokio::io::duplex(4096));
    let answers = tokio::spawn(async move {
      let mut hears = BufReader::new(hears);
      for seconds in seconds {
        let mut call = Vec::new();
        hears.read_until(0, &mut call).await.unwrap();
        call.pop();
        let call: Value = serde_json::from_slice(&call).unwrap();
        assert_eq!(
          (&call["method"], &call["sessionId"]),
          (&json!("Performance.getMetrics"), &json!("S"))
        );
        let metrics = json!([{"name": "Timestamp", "value": 9e5}, {"name": "ThreadTime", "value": seconds}]);
        let answer = json!({"id": call["id"], "result": {"metrics": metrics}, "sessionId": "S"});
        says.write_all(format!("{answer}\0").as_bytes()).await.unwrap();
      }
      // The browser is still there.
      says
    });
    (Arc::new(Devtools::on(to, from)), AbortOnDropHandle::new(answers))
  }

  async fn silence(seconds: Vec<f64>, longest: Duration) -> Silence {
    let (devtools, _page) = page(seconds);
    let patience = Patience {
      between_looks: Duration::from_millis(1),
      longest,
    };
    timeout(LONG * 2, is_too_long(devtools, "S".into(), patience))
      .await
      .expect("an end")
  }

  #[tokio::test]
  async fn web_silence_is_measured_by_what_the_page_has_worked() {
    let slow = |looks: u32| (0..looks).map(|look| 30.0 + f64::from(look) * 0.07);
    let short = Duration::from_millis(300);
    assert_eq!(
      silence(slow(114).collect(), short).await,
      Silence::Waits(short),
      "that is 7.9 seconds"
    );
    let endless = slow(114).chain([38.1]);
    assert_eq!(silence(endless.collect(), LONG).await, Silence::Works);
    let moved_to_another_process = vec![30.0, 37.9, 0.1, 8.0];
    assert_eq!(silence(moved_to_another_process, short).await, Silence::Waits(short));
  }
}
