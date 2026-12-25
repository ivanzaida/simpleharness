use std::sync::Arc;

use serde_json::{Value, json};

use super::devtools::{CallError, Devtools};

/// Its pages share their cookies, and no other page has them.
pub struct Context {
  devtools: Arc<Devtools>,
  pub id: String,
}

pub struct Opened {
  /// The outermost frame has the same name.
  pub target: String,
  pub session: String,
}

impl Context {
  pub async fn open(devtools: &Arc<Devtools>, gate: u16) -> Result<Self, CallError> {
    let context = json!({
      "disposeOnDetach": true,
      "proxyServer": format!("socks5://127.0.0.1:{gate}"),
      // Without it the browser goes past the proxy to this computer.
      "proxyBypassList": "<-loopback>",
    });
    let context = devtools.call(None, "Target.createBrowserContext", context).await?;
    let context = Self {
      devtools: devtools.clone(),
      id: text(&context, "browserContextId"),
    };
    let deny = json!({"behavior": "deny", "browserContextId": context.id});
    devtools.call(None, "Browser.setDownloadBehavior", deny).await?;
    Ok(context)
  }

  pub async fn page(&self) -> Result<Opened, CallError> {
    let target = json!({"url": "about:blank", "browserContextId": self.id});
    let target = self.devtools.call(None, "Target.createTarget", target).await?;
    let target = text(&target, "targetId");
    let attach = json!({"targetId": target, "flatten": true});
    let attached = self.devtools.call(None, "Target.attachToTarget", attach).await?;
    Ok(Opened {
      target,
      session: text(&attached, "sessionId"),
    })
  }
}

impl Drop for Context {
  fn drop(&mut self) {
    let end = json!({"browserContextId": self.id});
    drop(self.devtools.call(None, "Target.disposeBrowserContext", end));
  }
}

pub fn text(answer: &Value, name: &str) -> String {
  answer[name].as_str().unwrap_or_default().into()
}
