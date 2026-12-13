//! How often a holder may try to issue a token.

use laravel::context::Context;
use laravel::http::{Middleware, Next};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};

use crate::Holder;
use crate::acting::Holders;
use crate::events::IssuingLimitReached;

/// How often a user may try to issue a token, each try with their password: counted by account, wherever the tries
/// come from, so a thief of the session guesses no faster by changing addresses (OWASP ASVS 6.3.1).
const ISSUING_PER_MINUTE: Limit = Limit::per_minute(6);

/// The ceiling over the minutes, far below ASVS's 100 an hour: 20 tries at once, then one more every three minutes.
/// Reaching it dispatches [`IssuingLimitReached`].
const ISSUING_PER_HOUR: Limit = Limit::per_hour(20);

/// How often a holder is told they reached the ceiling: once an hour, however often a try comes back and is used up.
const TOLD_PER_HOUR: Limit = Limit::per_hour(1);

/// Marks a request whose try [`IssuingLimit`] counted already, among the hidden values of its context.
const COUNTED: &str = "api-tokens.issuing-counted";

/// Limits how often the signed-in user may try to issue a token, counting each try before the route checks the password.
///
/// Tries that arrive together can't all slip through while the first is still hashing: 6 a minute and, over the hour,
/// 20 at once and then one every three minutes, for each account. A try beyond gets `429`; the one that uses the hour
/// up dispatches [`IssuingLimitReached`], at most once an hour.
///
/// The package's own `POST /api-tokens` has it. Put it on a route of your own that issues a token with the user's
/// password, such as a form in the profile:
///
/// ```ignore
/// route.post("/profile/tokens", profile::tokens::store).middleware(IssuingLimit);
/// ```
///
/// A token issued in a request without it counts the same way when it is issued, after the password check.
#[derive(Debug, Clone, Copy)]
pub struct IssuingLimit;

impl Middleware for IssuingLimit {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let holders = *laravel::resolve::<Holders>().await?;
        let Some(holder) = (holders.signed_in_holder)(&request).await? else {
            return Err(laravel::abort(401));
        };
        count_try(&holder).await?;
        laravel::context::add_hidden(COUNTED, true);

        Ok(next.run(request).await)
    }
}

/// Counts a token being issued for `holder` in a request that [`IssuingLimit`] didn't count yet. Outside a request,
/// such as in a job, a seeder or a console command, nothing counts.
pub(crate) async fn count_unless_counted(holder: &Holder) -> laravel::Result<()> {
    let in_request = Context::current().is_some_and(|context| context.is_request());
    if in_request && laravel::context::get_hidden::<bool>(COUNTED).is_none() {
        count_try(holder).await?;
    }

    Ok(())
}

/// Counts a try to issue a token for `holder`, or fails with `429` beyond the limits.
async fn count_try(holder: &Holder) -> laravel::Result<()> {
    rate_limit::attempt(&format!("api-tokens:issue-minute:{holder}"), ISSUING_PER_MINUTE).await??;
    let hour = rate_limit::attempt(&format!("api-tokens:issue-hour:{holder}"), ISSUING_PER_HOUR).await??;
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
