//! Personal API tokens for Laravel for Rust applications.
//!
//! A holder, usually a user, issues bearer tokens for programs and devices. Each token acts as its holder within its
//! abilities, always expires, and can be revoked at any time. Requests send it in `Authorization: Bearer`; routes
//! take it through [`ApiTokenGuard`] and [`RequireAbilities`], and answer as RFC 6750 asks.
//!
//! Tokens look like `lrt_42_<40 letters and digits><6 checksum characters>`, so secret scanners recognise a leaked
//! one, and only a SHA-256 hash of the secret is stored.
#![warn(
    missing_docs,
    missing_debug_implementations,
    clippy::clone_on_ref_ptr,
    clippy::missing_errors_doc,
    clippy::must_use_candidate
)]

mod ability;
mod acting;
mod commands;
mod guard;
mod holder;
mod issue;
mod menu;
mod middleware;
mod plain;
mod settings;
mod switch;
mod token;
pub mod tokens;
#[cfg(feature = "ui")]
mod ui;

use laravel::auth::Authenticatable;
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

pub use ability::{Abilities, Ability};
pub use guard::{
    ApiTokenGuard, Authentication, CurrentToken, MISSING_ABILITY, Rejection, SEVERAL_TOKENS, TOKEN_IN_URL,
    UNAUTHENTICATED, authenticate, current_token,
};
pub use holder::{HasApiTokens, USER};
pub use issue::{
    ABILITY_NOT_GRANTABLE, LIFETIME_OUT_OF_RANGE, NewAccessToken, PendingToken, TOO_MANY_TOKENS, UNKNOWN_ABILITY,
};
pub use menu::{MenuItem, menu};
pub use middleware::RequireAbilities;
pub use switch::management;
pub use token::ApiToken;
#[cfg(feature = "ui")]
pub use ui::assert_ui_current;

/// Every message the package answers with, by a name with the package's prefix.
///
/// A name is `api_tokens_` and its constant's name in lowercase, such as `api_tokens_too_many_tokens`, so it can't
/// collide with another package's in the application's translations.
///
/// They are the errors of the guard, the middleware and issuing, as English sentences. An application translates
/// them by their text, such as by handing this list to its translations, so a new message in an update is never
/// missed.
pub const MESSAGES: &[(&str, &str)] = &[
    ("api_tokens_unauthenticated", UNAUTHENTICATED),
    ("api_tokens_token_in_url", TOKEN_IN_URL),
    ("api_tokens_several_tokens", SEVERAL_TOKENS),
    ("api_tokens_missing_ability", MISSING_ABILITY),
    ("api_tokens_too_many_tokens", TOO_MANY_TOKENS),
    ("api_tokens_unknown_ability", UNKNOWN_ABILITY),
    ("api_tokens_ability_not_grantable", ABILITY_NOT_GRANTABLE),
    ("api_tokens_lifetime_out_of_range", LIFETIME_OUT_OF_RANGE),
];

use crate::acting::Holders;
use crate::plain::WithoutChecksum;
use crate::settings::Settings;

laravel::db::migrations!(fn migrations = "database/migrations");

/// Registers the package's table, its guard for the holder type `U`, its commands and the application's choices;
/// add it in the app's `with_providers`.
///
/// ```ignore
/// providers.add(
///     ApiTokensServiceProvider::new::<User>()
///         .prefix("cm")
///         .abilities(Abilities::new([Ability::new("posts:read", "Read posts").preselected()])),
/// );
/// ```
#[derive(Debug)]
pub struct ApiTokensServiceProvider {
    settings: Settings,
    holders: Holders,
    register_guard: fn(&mut Registrar),
}

impl ApiTokensServiceProvider {
    /// The provider for an application whose tokens are held by `U`, usually its `User`.
    #[must_use]
    pub fn new<U: HasApiTokens + Authenticatable>() -> Self {
        Self {
            settings: Settings::default(),
            holders: Holders::of::<U>(),
            register_guard: |app| {
                app.instance(ApiTokenGuard::<U>::default());
            },
        }
    }

    /// How every token begins, such as `cm` for `cm_42_…`: 1 to 16 lowercase letters and digits, `lrt` unless set.
    /// Secret scanners look for it, so pick one that tells your application's tokens apart. Changing it later ends no
    /// token: the checksum covers the prefix a token was issued with.
    #[must_use]
    pub fn prefix(mut self, prefix: impl Into<String>) -> Self {
        self.settings.prefix = prefix.into();
        self
    }

    /// The abilities a token may be given, in the order the token page shows them.
    #[must_use]
    pub fn abilities(mut self, abilities: Abilities) -> Self {
        self.settings.abilities = abilities;
        self
    }

    /// How many days a token works unless its holder chooses otherwise: 90 unless set.
    #[must_use]
    pub fn lifetime_in_days(mut self, days: u16) -> Self {
        self.settings.lifetime_days = days;
        self
    }

    /// How many days a token may work at most: 365 unless set. There are no tokens that never expire.
    #[must_use]
    pub fn max_lifetime_in_days(mut self, days: u16) -> Self {
        self.settings.max_lifetime_days = days;
        self
    }

    /// How many working tokens a holder may have at once: 20 unless set. Each is a key to the account, so a
    /// forgotten heap of them is a risk nobody looks after; expired tokens don't count.
    #[must_use]
    pub fn max_tokens_per_holder(mut self, tokens: u64) -> Self {
        self.settings.max_tokens_per_holder = tokens;
        self
    }

    /// How many tokens from one address are looked up at once: 100 unless set. More at the same moment get `429`,
    /// working ones too. A working token gives its place back when its lookup ends, so clients that send in parallel
    /// from one address, such as agents behind a NAT, get in up to this number; a failed one keeps it, so guesses
    /// that arrive together stop after about this many lookups.
    #[must_use]
    pub fn max_lookups_at_once(mut self, count: u32) -> Self {
        self.settings.max_lookups_at_once = count;
        self
    }

    /// Lets in tokens without a checksum, `<prefix>_<id>_<secret>`, such as those an application issued before it
    /// used this package. Only for moving over: a new application never needs it, and its tokens keep one format.
    /// The secret is checked the same way either way; the checksum only helps secret scanners.
    #[must_use]
    pub fn accept_tokens_without_checksum(mut self) -> Self {
        self.settings.without_checksum = WithoutChecksum::Accepted;
        self
    }
}

impl ServiceProvider for ApiTokensServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.discover(env!("CARGO_CRATE_NAME"));
        app.instance(self.settings.clone());
        app.instance(self.holders);
        (self.register_guard)(app);
    }

    fn boot(&self, _app: &Container) -> impl Future<Output = laravel::Result<()>> + Send {
        std::future::ready(self.settings.check())
    }
}

/// The routes with which the signed-in user looks after their own tokens, under `/api-tokens`, answering while
/// [`management`] is on. Mount them where the application's signed-in users are:
///
/// ```ignore
/// route.prefix("/settings").middleware(Authenticate).group(laravel_rust_api_tokens::routes);
/// ```
///
/// Issuing a token asks for the user's password and is limited to 6 attempts a minute.
pub fn routes(route: &mut Router) {
    route.middleware(switch::WhileSwitchedOn).group(|route| {
        route.get("/api-tokens", tokens::index);
        route
            .post("/api-tokens", tokens::store)
            .middleware(Throttle::per_minute(6).bucket("api-tokens"));
        route.delete("/api-tokens", tokens::destroy_all);
        route.delete("/api-tokens/{api_token}", tokens::destroy);
    });
}

/// Revokes every token of the holders of `kind` with these stored keys. Returns how many there were.
pub(crate) async fn revoke_all_of(kind: &str, ids: &[i64]) -> laravel::Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }

    ApiToken::query()
        .filter(ApiToken::holder_type.eq(kind))
        .filter(ApiToken::holder_id.is_in(ids.to_vec()))
        .delete()
        .await
}

/// Deletes the tokens that expired more than `hours` ago, as `api-tokens:prune-expired` does. Returns how many.
///
/// # Errors
///
/// When the tokens can't be deleted.
pub async fn prune_expired(hours: u32) -> laravel::Result<u64> {
    let before = laravel::now().checked_sub(i64::from(hours).hours())?.timestamp();

    ApiToken::query().filter(ApiToken::expires_at.lt(before)).delete().await
}
