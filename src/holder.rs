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
///     type Key = u64;
///
///     async fn find_token_holder(kind: &str, id: u64) -> laravel::Result<Option<Self>> {
///         if kind != laravel_rust_api_tokens::USER {
///             return Ok(None);
///         }
///         User::query().find(id).await
///     }
///
///     fn token_holder_id(&self) -> u64 {
///         self.id
///     }
/// }
/// ```
///
/// Tokens keep their holder's kind and key, not a foreign key, so nothing deletes them along with a holder: revoke
/// them where holders are deleted, with [`revoke_tokens`](HasApiTokens::revoke_tokens). A deleted holder's tokens
/// already open nothing, and `api-tokens:prune-expired` clears them out once they expire.
pub trait HasApiTokens: Send + Sync + Sized + 'static {
    /// The type of its key: `u64` in an application from `laravel new --rust`, `i64` where the models say so. Tokens
    /// store it as a signed 64-bit `holder_id`; a key that doesn't fit there can't hold a token.
    type Key: Copy + PartialEq + Send + Sync + TryFrom<i64> + TryInto<i64>;

    /// The holder stored as `kind` under `id`, if there still is one. `None` for a kind that isn't this type's.
    fn find_token_holder(kind: &str, id: Self::Key) -> impl Future<Output = laravel::Result<Option<Self>>> + Send;

    /// What kind of holder this is, stored with its tokens: [`USER`] unless the application has more than one kind,
    /// such as an enum of users and service accounts that answers per holder. At most 32 characters, the length of
    /// the column. It is the only place the kind is decided.
    fn holder_kind(&self) -> &'static str {
        USER
    }

    /// Its key among holders of its kind, such as `users.id`.
    fn token_holder_id(&self) -> Self::Key;

    /// Whether the holder's tokens work right now, such as while the account is active. Asked on every request, so
    /// they stop working the moment it no longer holds. Yes unless the application says otherwise.
    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        ready(Ok(true))
    }

    /// Whether the holder may give a token `ability`, such as when they hold the permission it stands for. Yes
    /// unless the application says otherwise. Asked when a token is issued and on every request it makes, once for
    /// each of its abilities: a token keeps only those its holder may still give, so a token never does more than
    /// its holder may now. Keep it cheap, and don't remember it across requests, or a right taken away lives on.
    fn may_grant(&self, ability: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
        let _ = ability;
        ready(Ok(true))
    }

    /// Which of `abilities` the holder may give a token, in their order. Asks [`may_grant`](Self::may_grant) for
    /// each, unless the application answers them together, such as from the holder's permissions loaded once. Asked
    /// on every request a token makes, for the token's abilities, and when a token is issued.
    fn grantable(&self, abilities: Vec<Ability>) -> impl Future<Output = laravel::Result<Vec<Ability>>> + Send {
        async move {
            let mut given = Vec::with_capacity(abilities.len());
            for ability in abilities {
                if self.may_grant(&ability).await? {
                    given.push(ability);
                }
            }

            Ok(given)
        }
    }

    /// A new token named `name`, such as "iPhone", issued when awaited.
    ///
    /// ```ignore
    /// let issued = user.create_token("iPhone").abilities([READ_POSTS]).expires_in_days(30).await?;
    ///
    /// issued.plain_text_token.expose(); // show it once
    /// ```
    fn create_token(&self, name: impl Into<String>) -> PendingToken<'_, Self> {
        PendingToken::new(self, name.into())
    }

    /// The holder's tokens, newest first, expired ones too.
    fn tokens(&self) -> impl Future<Output = laravel::Result<Vec<ApiToken>>> + Send {
        let (kind, id) = (self.holder_kind(), stored_holder_id(self));

        async move { ApiToken::held_by(kind, id?).await }
    }

    /// Revokes every token of the holder, such as when their password changes or they sign in on a new device.
    /// Returns how many there were.
    fn revoke_tokens(&self) -> impl Future<Output = laravel::Result<u64>> + Send {
        let (kind, id) = (self.holder_kind(), stored_holder_id(self));

        async move { crate::revoke_all_of(kind, &[id?]).await }
    }
}

/// The holder's key as its tokens store it in `holder_id`, such as for a log of what a token did.
///
/// # Errors
///
/// When the key doesn't fit a signed 64-bit integer: such a holder can't hold a token.
pub fn stored_holder_id(holder: &impl HasApiTokens) -> laravel::Result<i64> {
    holder
        .token_holder_id()
        .try_into()
        .map_err(|_too_large| laravel::Error::msg("A token holder's key must fit a signed 64-bit integer."))
}

/// Which of `asked` the holder may give, from [`HasApiTokens::grantable`]: only abilities that were asked, each once,
/// whatever an application's `grantable` returns, so a token never gains an ability through it.
pub(crate) async fn granted(holder: &impl HasApiTokens, asked: &[Ability]) -> laravel::Result<Vec<Ability>> {
    let given = holder.grantable(asked.to_vec()).await?;

    Ok(asked
        .iter()
        .copied()
        .filter(|ability| given.contains(ability))
        .collect())
}
