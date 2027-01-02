//! What a phone gets of the runner here. It speaks only [`Phone`], so what is not in there it cannot do, and it hears only what it
//! can show: the end of the chat that is open, and of all others how they stand.

mod asks;
mod keeps;
mod lines;
mod story;

use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_devices::way;
use simpleharness_link::messages::{Ask as There, Messages, Reply as Theirs, With as WithThere};
use simpleharness_link::phone::{Ask, Message, Phone, Reply, With};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, Window, refuse_one, serve_one};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::visible::name_written_out;
use simpleharness_link::window::Link;
use simpleharness_link::worktree::Stand;
use simpleharness_link::{chat, phone};
use tokio::io::duplex;
use tokio::sync::{mpsc, oneshot};

use super::GivesWay;
use keeps::{Keeps, Wish};

type Said<T> = Result<T, Told>;

/// In the place of the runner, for phones.
pub struct Phones {
  runner: Arc<GivesWay>,
  /// How the person calls the phone that comes in here.
  phone: Arc<str>,
}

impl Phones {
  pub fn new(runner: Arc<GivesWay>, phone: &str) -> Self {
    Self {
      runner,
      phone: phone.into(),
    }
  }
}

impl Runner for Phones {
  fn name(&self) -> &str {
    self.runner.name()
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let (ours, theirs) = duplex(64 * 1024);
    tokio::spawn(serves(way(ours), self.runner.clone(), self.phone.clone()));
    Box::pin(async { Ok(way(theirs)) })
  }
}

async fn serves(way: Way, runner: Arc<GivesWay>, phone: Arc<str>) {
  let (link, heard) = match Link::open(&*runner).await {
    Ok(open) => open,
    Err(error) => return refuse_one::<Phone>(way, &error.told()).await,
  };
  let (wishes, wished) = mpsc::channel(16);
  let service = OfPhone {
    runner: link.clone(),
    wishes: wishes.clone(),
    phone,
  };
  // The phone comes again by itself, and then hears why there is no runner any more.
  tokio::select! {
    () = serve_one(way, Arc::new(service)) => {}
    () = Keeps::new(link, wishes.downgrade(), wished).keep(heard, &runner) => {}
  }
}

struct OfPhone {
  runner: Link<Messages>,
  wishes: mpsc::Sender<Wish>,
  phone: Arc<str>,
}

impl Service for OfPhone {
  type Talk = Phone;

  fn answer<'a>(&'a self, window: &'a Window<Phone>, ask: Ask) -> BoxFuture<'a, Result<Reply, String>> {
    Box::pin(async move { self.does(window, ask).await.map_err(|why| why.sentence) })
  }

  fn is_large(ask: &Ask) -> bool {
    matches!(ask, Ask::Picture { .. } | Ask::Step { .. })
  }

  fn works(&self) -> bool {
    false
  }
}

impl OfPhone {
  fn theirs(&self, message: Message) -> chat::Message {
    chat::Message {
      text: message.text,
      images: message.pictures,
      command: None,
      device: Some(self.phone.to_string()),
    }
  }

  async fn does(&self, window: &Window<Phone>, ask: Ask) -> Said<Reply> {
    match ask {
      Ask::Follow => self.wishes(|done| Wish::Follow(window.clone(), done)).await?,
      Ask::Open { chat, look } => self.wishes(|done| Wish::Open { chat, look, done }).await??,
      Ask::Older { look } => self.wishes(|done| Wish::Older { look, done }).await?,
      Ask::Close { look } => self.wishes(|done| Wish::Close { look, done }).await?,
      Ask::Step { chat, step } => return self.step(chat, &step).await,
      Ask::Picture { chat, name } => {
        return match self.asks(There::Picture { chat, name }).await? {
          Theirs::Picture(image) => Ok(Reply::Picture { image }),
          _ => Err(unexpected()),
        };
      }
      Ask::Whole { chat, waiting } => {
        let message = self.whole(chat, waiting).await?;
        return Ok(Reply::Whole { message });
      }
      Ask::Say { chat, message, with } => self.says(chat, message, with).await?,
      Ask::SayInstead {
        chat,
        of,
        message,
        with,
      } => {
        let ask = There::SayInstead {
          thinking_since: None,
          chat,
          of,
          message: self.theirs(message),
          with: with_there(with),
        };
        self.done(ask).await?;
      }
      Ask::Change { chat, waiting, message } => self.changes(chat, waiting, message).await?,
      Ask::Steer { chat, waiting } => self.done(There::SendNow { chat, waiting }).await?,
      Ask::DoNotSend { chat, waiting } => {
        self
          .takes_out(chat, waiting)
          .await?
          .ok_or_else(|| told!("phone.no_message"))?;
        self.done(There::LetGo { chat, waiting }).await?;
      }
      Ask::Stop { chat } => self.done(There::Stop(chat)).await?,
      Ask::TryAgain { chat, with } => {
        let with = with_there(with);
        self.done(There::TryAgain { chat, with }).await?;
      }
      Ask::Answer { chat, question, answer } => {
        let asked = self.wishes(|done| Wish::Question { chat, question, done }).await?;
        // Somebody was faster, at the computer or on another phone, and the news of that are on their way.
        let Some(asked) = asked else {
          return Ok(Reply::Done);
        };
        let reply = asks::reply(&asked, answer).ok_or_else(|| told!("phone.not_known"))?;
        self.done(There::Answer { chat, question, reply }).await?;
      }
      Ask::Mode { chat, mode } => self.done(There::Mode { chat, mode }).await?,
      Ask::Rename { chat, title } => self.done(There::Rename { chat, title }).await?,
      Ask::PutAway { chat, away } => self.done(There::PutAway { chat, away }).await?,
      Ask::Worktrees { chat } => {
        let all = self.worktrees(chat).await?;
        return Ok(Reply::Worktrees { all });
      }
      Ask::Delete { chat, seen } => {
        let ask = match seen.is_empty() {
          true => There::Delete(chat),
          false => There::DeleteWithWorktrees {
            chat,
            seen: seen.into_iter().collect(),
          },
        };
        self.done(ask).await?;
      }
      Ask::Models { account } => {
        let Theirs::Models(all) = self.asks(There::Models(account)).await? else {
          return Err(unexpected());
        };
        let all = all.into_iter().map(|model| phone::Model {
          id: model.id,
          name: model.name,
          efforts: model.efforts,
        });
        return Ok(Reply::Models { all: all.collect() });
      }
      Ask::Begin {
        project,
        mode,
        message,
        with,
      } => {
        let ask = There::Begin {
          project,
          mode: Some(mode),
          servers: Default::default(),
        };
        let Theirs::Begun(chat) = self.asks(ask).await? else {
          return Err(unexpected());
        };
        if let Err(why) = self.says(chat, message, with).await {
          // Nothing was said in it, and the phone keeps the message.
          let _ = self.asks(There::Delete(chat)).await;
          return Err(why);
        }
        return Ok(Reply::Begun { chat });
      }
      Ask::Unknown => return Err(told!("phone.not_known")),
    }
    Ok(Reply::Done)
  }

  async fn wishes<T>(&self, wish: impl FnOnce(oneshot::Sender<T>) -> Wish) -> Said<T> {
    let (done, is_done) = oneshot::channel();
    let _ = self.wishes.send(wish(done)).await;
    is_done.await.map_err(|_| told!("runner.closed"))
  }

  async fn asks(&self, ask: There) -> Said<Theirs> {
    let reply = self.runner.ask(ask).await.map_err(|error| error.told())?;
    reply.map_err(|refusal| refusal.told)
  }

  async fn done(&self, ask: There) -> Said<()> {
    self.asks(ask).await.map(drop)
  }

  async fn says(&self, chat: chat::ChatId, message: Message, with: With) -> Said<()> {
    let ask = There::Say {
      thinking_since: None,
      chat,
      message: self.theirs(message),
      with: with_there(with),
      place: None,
    };
    self.done(ask).await
  }

  async fn takes_out(&self, chat: chat::ChatId, waiting: u64) -> Said<Option<(chat::Message, WithThere)>> {
    match self.asks(There::TakeOut { chat, waiting }).await? {
      Theirs::TookOut(taken) => Ok(taken.map(|taken| (taken.message, taken.with))),
      Theirs::AgentHasIt => Ok(None),
      _ => Err(unexpected()),
    }
  }

  /// If the connection breaks between the two, the runner puts it back by itself.
  async fn whole(&self, chat: chat::ChatId, waiting: u64) -> Said<Option<Message>> {
    let Some((message, with)) = self.takes_out(chat, waiting).await? else {
      return Ok(None);
    };
    let ours = Message {
      text: message.text.clone(),
      pictures: message.images.clone(),
    };
    let back = There::PutBack {
      chat,
      waiting,
      message,
      with,
      once: None,
    };
    self.done(back).await?;
    Ok(Some(ours))
  }

  async fn changes(&self, chat: chat::ChatId, waiting: u64, message: Message) -> Said<()> {
    let taken = self.takes_out(chat, waiting).await?;
    let (before, with) = taken.ok_or_else(|| told!("phone.no_message"))?;
    let mut changed = self.theirs(message);
    // A phone knows no commands, so one stays as long as the text still begins with it.
    changed.command = before.command.clone();
    let back = |message: chat::Message| There::PutBackChanged {
      chat,
      waiting,
      message,
      with: with.clone(),
      once: None,
    };
    if let Err(why) = self.done(back(changed)).await {
      self.done(back(before)).await?;
      return Err(why);
    }
    Ok(())
  }

  async fn step(&self, chat: chat::ChatId, step: &str) -> Said<Reply> {
    let step = step.parse().unwrap_or(0);
    let (output, files) = self.wishes(|done| Wish::Step { chat, step, done }).await?;
    let mut changes = Vec::new();
    for path in files {
      if let Theirs::FileChange(Some(change)) = self.asks(There::FileChange { chat, path }).await? {
        changes.push(compared(change).await);
      }
    }
    Ok(Reply::Step(phone::Inside { output, changes }))
  }

  async fn worktrees(&self, chat: chat::ChatId) -> Said<Vec<phone::Worktree>> {
    let Theirs::WorktreesOfChat(all) = self.asks(There::WorktreesOfChat(chat)).await? else {
      return Err(unexpected());
    };
    let own = all.into_iter().map(|of| of.look).filter(|look| look.chats == [chat]);
    let shown = own.map(|look| {
      let id = look.worktree.id;
      let branch = |branch: &str| (!branch.is_empty()).then(|| name_written_out(branch));
      let without = |seen: String| phone::Worktree {
        id,
        branch: branch(&look.worktree.branch),
        commits: 0,
        unmerged: 0,
        lost: Vec::new(),
        lost_in_all: 0,
        seen,
      };
      match look.stand {
        Stand::There(contents) => phone::Worktree {
          branch: contents.branch.as_deref().and_then(branch),
          commits: contents.commits,
          unmerged: contents.unmerged,
          lost: contents
            .uncommitted
            .first
            .iter()
            .map(|name| name_written_out(name))
            .collect(),
          lost_in_all: contents.uncommitted.count,
          ..without(contents.seen)
        },
        Stand::Forgotten { unseen } => without(unseen.unwrap_or_default()),
        Stand::Unseen { unseen, .. } => without(unseen),
        Stand::NotMade | Stand::Gone | Stand::Replaced | Stand::Unknown(_) => without(String::new()),
      }
    });
    Ok(shown.collect())
  }
}

async fn compared(change: simpleharness_link::approval::FileChange) -> phone::Changed {
  let path = change.path.clone();
  let compared = tokio::task::spawn_blocking(move || asks::changed(&change)).await;
  let mut changed = compared.unwrap_or_else(|_| phone::Changed {
    path: String::new(),
    lines: Default::default(),
    shows: Vec::new(),
    left_out: true,
  });
  changed.path = name_written_out(&path);
  changed
}

fn with_there(with: With) -> WithThere {
  WithThere {
    account: with.account,
    model: with.model,
    effort: with.effort,
  }
}

fn with_here(with: &WithThere) -> With {
  With {
    account: with.account.clone(),
    model: with.model.clone(),
    effort: with.effort.clone(),
  }
}

fn unexpected() -> Told {
  told!("runner.no_answer")
}
