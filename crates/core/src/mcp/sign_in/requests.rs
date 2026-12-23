//! Only for a server on this computer, which rmcp's own client would ask through a proxy. For one elsewhere that client
//! stays: it looks at the addresses behind the names as well, so that nobody out there sends us to what is in here.

use axum::http::Response;
use reqwest::{Request, redirect};
use rmcp::transport::auth::{OAuthHttpClient, OAuthHttpClientFuture, OAuthHttpRedirectPolicy, OAuthHttpRequest};

use super::provider::{client, whole};
use crate::here::is_here;

const MOST_REDIRECTS: usize = 10;

pub struct Requests;

impl OAuthHttpClient for Requests {
  fn execute(&self, asked: OAuthHttpRequest) -> OAuthHttpClientFuture<'_> {
    Box::pin(async move {
      let request = Request::try_from(asked.request)?;
      let redirects = match asked.redirect_policy {
        OAuthHttpRedirectPolicy::Follow => follow(is_here(request.url())),
        // rmcp looks at them itself.
        _ => redirect::Policy::none(),
      };
      let response = client(request.url(), redirects)?.execute(request).await?;
      let (status, headers) = (response.status(), response.headers().clone());
      let mut answer = Response::new(whole(response).await?);
      *answer.status_mut() = status;
      *answer.headers_mut() = headers;
      Ok(answer)
    })
  }
}

/// The client that goes past the proxy cannot go through it, nor the other way round.
fn follow(from_here: bool) -> redirect::Policy {
  redirect::Policy::custom(move |attempt| {
    match is_here(attempt.url()) == from_here && attempt.previous().len() <= MOST_REDIRECTS {
      true => attempt.follow(),
      false => attempt.stop(),
    }
  })
}
