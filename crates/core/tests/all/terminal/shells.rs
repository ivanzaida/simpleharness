mod chats;
mod consoles;

use std::time::Duration;

use tokio::time::sleep;

use crate::runner::screen::soon;
use crate::runner::stage::Stage;

const PAUSE: Duration = Duration::from_millis(10);

/// The number of the program that was started as this one, the shell being the first.
async fn started(stage: &Stage, place: usize) -> u32 {
  soon(async {
    loop {
      match stage.started().get(place) {
        Some(number) => return *number,
        None => sleep(PAUSE).await,
      }
    }
  })
  .await
}
