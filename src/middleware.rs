//! Routes that need abilities.

use laravel::http::header::WWW_AUTHENTICATE;
use laravel::http::{Middleware, Next};
use laravel::prelude::*;

use crate::guard::{MISSING_ABILITY, Rejection, current_token};

/// Lets a request through only when its token has the abilities a route needs; put it after the guard.
///
/// ```ignore
/// route.middleware(Authenticate::via::<ApiTokenGuard<User>>()).group(|route| {
///     route.get("/posts", posts::index).middleware(RequireAbilities::any(["posts:read", "posts:write"]));
///     route.post("/posts", posts::store).middleware(RequireAbilities::all(["posts:write"]));
/// });
/// ```
///
/// A token without them gets `403` with `WWW-Authenticate: Bearer error="insufficient_scope", scope="…"` (RFC 6750
/// §3.1), naming what the route needs. A request let in without a token, such as by `acting_as` in a test, gets
/// `401`: it has no abilities to show.
#[derive(Debug, Clone)]
pub struct RequireAbilities {
    abilities: Vec<String>,
    needs: Needs,
}

#[derive(Debug, Clone, Copy)]
enum Needs {
    All,
    Any,
}

impl RequireAbilities {
    /// The token needs every one of `abilities`.
    #[must_use]
    pub fn all(abilities: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::new(abilities, Needs::All)
    }

    /// The token needs at least one of `abilities`.
    #[must_use]
    pub fn any(abilities: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::new(abilities, Needs::Any)
    }

    fn new(abilities: impl IntoIterator<Item = impl Into<String>>, needs: Needs) -> Self {
        Self {
            abilities: abilities.into_iter().map(Into::into).collect(),
            needs,
        }
    }
}

impl Middleware for RequireAbilities {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let Some(token) = current_token().await? else {
            return Err(Rejection::Missing.into_error());
        };
        let allowed = match self.needs {
            Needs::All => self.abilities.iter().all(|ability| token.can(ability)),
            Needs::Any => self.abilities.iter().any(|ability| token.can(ability)),
        };
        if !allowed {
            let challenge = format!(
                r#"Bearer error="insufficient_scope", scope="{}""#,
                self.abilities.join(" ")
            );
            return Err(laravel::abort_with(403, MISSING_ABILITY).with_header(WWW_AUTHENTICATE, challenge));
        }

        Ok(next.run(request).await)
    }
}
