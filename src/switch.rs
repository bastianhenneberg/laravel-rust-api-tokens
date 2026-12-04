//! The package's one switch: whether the routes for looking after one's tokens answer.

use laravel::feature::{self, flag};
use laravel::http::{Middleware, Next, Request, Response};

/// The switch for the routes with which users look after their own tokens, stored application-wide under
/// `api_tokens`, on unless switched off.
///
/// Off, every route of [`routes`](crate::routes) answers `404`, as a path that doesn't exist. Tokens keep working
/// either way: [`ApiTokenGuard`](crate::ApiTokenGuard) and [`RequireAbilities`](crate::RequireAbilities) don't ask
/// it, so switching it off locks no program out. To stop a holder's tokens, answer no in
/// [`may_use_tokens`](crate::HasApiTokens::may_use_tokens).
///
/// ```ignore
/// use laravel::feature;
///
/// feature::deactivate(laravel_rust_api_tokens::management).await?;
/// ```
#[flag(name = "api_tokens")]
pub fn management() -> bool {
    true
}

#[derive(Debug)]
pub(crate) struct WhileSwitchedOn;

impl Middleware for WhileSwitchedOn {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        laravel::abort_unless(feature::active(management).await?, 404)?;

        Ok(next.run(request).await)
    }
}
