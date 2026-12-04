//! Whoever holds tokens: the application's users, and perhaps service accounts.

use std::future::ready;

use crate::{Ability, ApiToken, PendingToken};

/// The kind of holder every application has: its users.
pub const USER: &str = "user";

/// Whoever holds API tokens. Implement it on the application's `User`, and on any other kind of holder, such as a
/// service account, with a [kind](HasApiTokens::holder_kind) of its own.
///
/// ```ignore
/// impl HasApiTokens for User {
///     async fn find_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
///         if kind != laravel_rust_api_tokens::USER {
///             return Ok(None);
///         }
///         User::query().find(id).await
///     }
///
///     fn token_holder_id(&self) -> i64 {
///         self.id
///     }
/// }
/// ```
///
/// Tokens keep their holder's kind and key, not a foreign key, so nothing deletes them along with a holder: revoke
/// them where holders are deleted, with [`revoke_tokens`](HasApiTokens::revoke_tokens) or
/// [`revoke_all_of`](crate::revoke_all_of).
pub trait HasApiTokens: Send + Sync + Sized + 'static {
    /// The holder stored as `kind` under `id`, if there still is one. `None` for a kind that isn't this type's.
    fn find_token_holder(kind: &str, id: i64) -> impl Future<Output = laravel::Result<Option<Self>>> + Send;

    /// What kind of holder this is, stored with its tokens: [`USER`] unless the application has more than one kind.
    fn holder_kind(&self) -> &'static str {
        USER
    }

    /// Its key among holders of its kind, such as `users.id`.
    fn token_holder_id(&self) -> i64;

    /// Whether the holder's tokens work right now, such as while the account is active. Asked on every request, so
    /// they stop working the moment it no longer holds. Yes unless the application says otherwise.
    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        ready(Ok(true))
    }

    /// Whether the holder may give a token `ability`, such as when they hold the permission it stands for. Yes
    /// unless the application says otherwise. Every request a token makes still acts as its holder, with the
    /// holder's own rights, so a token never does more than its holder.
    fn may_grant(&self, ability: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
        let _ = ability;
        ready(Ok(true))
    }

    /// A new token named `name`, such as "iPhone", issued when awaited.
    ///
    /// ```ignore
    /// let issued = user.create_token("iPhone").abilities(["posts:read"]).expires_in_days(30).await?;
    ///
    /// issued.plain_text_token; // show it once
    /// ```
    fn create_token(&self, name: impl Into<String>) -> PendingToken<'_, Self> {
        PendingToken::new(self, name.into())
    }

    /// The holder's tokens, newest first, expired ones too.
    fn tokens(&self) -> impl Future<Output = laravel::Result<Vec<ApiToken>>> + Send {
        ApiToken::held_by(self.holder_kind(), self.token_holder_id())
    }

    /// Revokes every token of the holder, such as when their password changes or they sign in on a new device.
    /// Returns how many there were.
    fn revoke_tokens(&self) -> impl Future<Output = laravel::Result<u64>> + Send {
        let (kind, id) = (self.holder_kind(), self.token_holder_id());

        async move { crate::revoke_all_of(kind, &[id]).await }
    }
}
