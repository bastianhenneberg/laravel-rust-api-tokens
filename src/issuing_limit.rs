//! How often a holder may try to issue a token.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use laravel::context::Context;
use laravel::errors::Errors;
use laravel::http::header::RETRY_AFTER;
use laravel::http::{Middleware, Next};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit, TooManyAttempts};
use laravel::validation::InvalidInput;

use crate::Holder;
use crate::acting::Holders;
use crate::events::IssuingLimitReached;
use crate::messages::{ISSUING_THROTTLED, ISSUING_THROTTLED_ONE_SECOND};

/// How often a user may try to issue a token, each try with their password: counted by account, wherever the tries
/// come from, so a thief of the session guesses no faster by changing addresses (OWASP ASVS 6.3.1).
const ISSUING_PER_MINUTE: Limit = Limit::per_minute(6);

/// The ceiling over the minutes, far below ASVS's 100 an hour: 20 tries at once, then one more every three minutes.
/// Reaching it dispatches [`IssuingLimitReached`].
const ISSUING_PER_HOUR: Limit = Limit::per_hour(20);

/// How often a holder is told they reached the ceiling: once an hour, however often a try comes back and is used up.
const TOLD_PER_HOUR: Limit = Limit::per_hour(1);

/// Limits how often the signed-in user may try to issue a token, counting each try before the route checks the
/// password.
///
/// Tries that arrive together can't all slip through while the first is still hashing: 6 a minute and, over the hour,
/// 20 at once and then one every three minutes, for each account. Every try counts, also one that fails at the
/// password or the input. A try beyond the limits fails under `name` with [`ISSUING_THROTTLED`], which says how many
/// seconds to wait, so a browser form shows it next to the token's name; a JSON client gets it with `429` and
/// `Retry-After`. The try that uses the hour up dispatches [`IssuingLimitReached`], at most once an hour.
///
/// The package's own `POST /api-tokens` has it. Put it on a route of your own that issues a token with the user's
/// password, such as a form in the profile:
///
/// ```no_run
/// # mod profile {
/// #     pub mod tokens {
/// #         pub async fn store() -> &'static str {
/// #             "{}"
/// #         }
/// #     }
/// # }
/// # use laravel_rust_api_tokens::IssuingLimit;
/// # fn main() {
/// # laravel::Application::configure().with_routing(|routing, _| {
/// # routing.web(|route| {
/// route.post("/profile/tokens", profile::tokens::store).middleware(IssuingLimit);
/// # });
/// # });
/// # }
/// ```
///
/// A request it counted issues its tokens without counting them again. Without it, every token a request issues
/// counts when it is issued, for the token's holder.
#[derive(Debug, Clone, Copy)]
pub struct IssuingLimit;

impl Middleware for IssuingLimit {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let holders = *laravel::resolve::<Holders>().await?;
        let Some(holder) = (holders.signed_in_holder)(&request).await? else {
            return Err(laravel::abort(401));
        };
        count_try(&holder).await?;
        counted_by_the_middleware().await.store(true, Ordering::Relaxed);

        Ok(next.run(request).await)
    }
}

/// Counts a token being issued for `holder` in a request that [`IssuingLimit`] didn't count yet. Outside a request,
/// such as in a job, a seeder or a console command, nothing counts.
pub(crate) async fn count_unless_counted(holder: &Holder) -> laravel::Result<()> {
    let in_request = Context::current().is_some_and(|context| context.is_request());
    if in_request && !counted_by_the_middleware().await.load(Ordering::Relaxed) {
        count_try(holder).await?;
    }

    Ok(())
}

/// Whether [`IssuingLimit`] counted the current request: a value of the request's own, which only this package
/// reaches and no job dispatched from the request takes along.
async fn counted_by_the_middleware() -> Arc<AtomicBool> {
    laravel::once(|| async { Arc::new(AtomicBool::new(false)) }).await
}

/// Counts a try to issue a token for `holder`, or refuses it beyond the limits.
async fn count_try(holder: &Holder) -> laravel::Result<()> {
    rate_limit::attempt(&format!("api-tokens:issue-minute:{holder}"), ISSUING_PER_MINUTE)
        .await?
        .map_err(|too_many| refused(&too_many))?;
    let hour = rate_limit::attempt(&format!("api-tokens:issue-hour:{holder}"), ISSUING_PER_HOUR)
        .await?
        .map_err(|too_many| refused(&too_many))?;
    if hour.remaining() == 0
        && rate_limit::attempt(&format!("api-tokens:issue-told:{holder}"), TOLD_PER_HOUR)
            .await?
            .is_ok()
    {
        IssuingLimitReached {
            holder_type: holder.kind.clone(),
            holder_id: holder.id,
        }
        .dispatch()
        .await?;
    }

    Ok(())
}

/// A try beyond the limits, refused as invalid input under `name`: the framework sends a browser form back with the
/// message, and an application that translates the package's messages shows it in the user's language. The
/// [`TriedTooOften`] around it tells [`answer_json_clients_with_429`] which invalid input it is.
fn refused(too_many: &TooManyAttempts) -> laravel::Error {
    let tried = TriedTooOften::waiting(too_many.retry_after().into());
    let invalid = InvalidInput::new().with("name", tried.message());

    laravel::Error::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        anyhow::Error::new(invalid).context(tried),
    )
}

/// A JSON client gets a refused try as `429` with `Retry-After`, as from every other limit, and the message in its
/// body; a browser form gets `422`, the only status the framework sends back to the form with its errors.
pub(crate) fn answer_json_clients_with_429(errors: &mut Errors) {
    errors.respond(|response, error, request| match error.downcast_ref::<TriedTooOften>() {
        Some(tried) if request.expects_json() => response
            .with_status(StatusCode::TOO_MANY_REQUESTS)
            .with_header(RETRY_AFTER, tried.seconds.to_string()),
        _ => response,
    });
}

/// How long a holder who tried too often waits for the next try.
#[derive(Debug)]
struct TriedTooOften {
    seconds: u64,
}

impl TriedTooOften {
    /// In whole seconds, rounded up as in `Retry-After` and at least one, so the message never invites a try that is
    /// still refused.
    fn waiting(wait: Duration) -> Self {
        let seconds = u64::try_from(wait.as_millis().div_ceil(1_000)).unwrap_or(u64::MAX);

        Self {
            seconds: seconds.max(1),
        }
    }

    fn message(&self) -> String {
        match self.seconds {
            1 => ISSUING_THROTTLED_ONE_SECOND.to_owned(),
            seconds => ISSUING_THROTTLED.replace(":seconds", &seconds.to_string()),
        }
    }
}

impl fmt::Display for TriedTooOften {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for TriedTooOften {}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::TriedTooOften;

    #[test]
    fn the_wait_is_rounded_up_so_the_next_try_is_allowed() {
        let seconds = |millis| TriedTooOften::waiting(Duration::from_millis(millis)).seconds;

        assert_eq!(seconds(0), 1);
        assert_eq!(seconds(1), 1);
        assert_eq!(seconds(1_001), 2);
        assert_eq!(seconds(60_000), 60);
    }

    #[test]
    fn one_second_is_said_in_the_singular() {
        let message = |seconds| TriedTooOften { seconds }.message();

        assert_eq!(
            message(1),
            "Too many tries to issue a token. Please try again in 1 second."
        );
        assert_eq!(
            message(42),
            "Too many tries to issue a token. Please try again in 42 seconds."
        );
    }
}
