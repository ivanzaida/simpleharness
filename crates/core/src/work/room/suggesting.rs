use simpleharness_link::messages::Refusal;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::Room;
use super::refusal::of_chat;
use super::waking::with;

impl Room {
  /// Comes back before the answer is there, for whoever wants to end everything in the chat waits for this.
  pub async fn suggests(&self, reply: u64, given_up: &CancellationToken) -> Result<Option<JoinHandle<()>>, Refusal> {
    let begins = async {
      let _one_at_a_time = self.beginning.lock().await;
      if self.chat.still_wants_plan().await.map_err(of_chat)? {
        return Ok(None);
      }
      let Some(due) = self.chat.begins_suggestion(reply).await.map_err(of_chat)? else {
        return Ok(None);
      };
      self.has_room_for(&due.by)?;
      let stop = due.stop();
      // With other tools than the reply had, nothing would come from the cache.
      self.kit.chat_history.offers(due.offered_history);
      let ready = stop.run_until_cancelled(self.answerer_as_offered(&with(&due.by))).await;
      Ok::<_, Refusal>(ready.transpose()?.map(|(by, offered)| (due, by, offered)))
    };
    let begun = given_up.run_until_cancelled(begins).await.transpose()?.flatten();
    Ok(begun.map(|(due, by, offered)| {
      let (chat, hidden) = (self.chat.clone(), self.kit.desk.hidden().clone());
      tokio::spawn(async move { chat.asks_for_suggestion(due, by, offered, hidden).await })
    }))
  }
}
