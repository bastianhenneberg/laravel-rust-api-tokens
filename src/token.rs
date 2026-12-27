//! The stored token.

use laravel::db::{self, Json};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::ability::EVERY_ABILITY;
use crate::events::{RevokedToken, TokensRevoked};
use laravel_rust_support::REMOVED;

use crate::{Ability, HasApiTokens, Holder};

/// A personal API token, acting as its holder within its abilities until it expires or is revoked.
///
/// Only a SHA-256 hash of its secret is kept: the secret is random and long, so a slow hash would only slow down
/// every request, and a leaked table opens nothing.
#[model]
pub struct ApiToken {
    /// Its key, part of the token so that it is found without searching by the secret.
    pub id: i64,
    /// What kind of holder it acts as, such as [`USER`](crate::USER).
    pub holder_type: String,
    /// Whom it acts as, among holders of that kind.
    pub holder_id: i64,
    /// What its holder calls it, such as "iPhone".
    pub name: String,
    #[serde(skip)]
    secret_hash: SecretHash,
    /// Whether it was issued without a checksum, such as by an application before it used this package. Only such a
    /// token may come without one, and only while the application accepts them.
    #[serde(skip)]
    issued_without_checksum: bool,
    /// The names of what it may be used for, such as `posts:read`; `*` for everything. As stored, except on the token
    /// a request came with, which has only those its holder may still give. Ask [`can`](Self::can) rather than
    /// reading them.
    pub abilities: Json<Vec<String>>,
    /// When it stops working. Every token has one.
    pub expires_at: Timestamp,
    /// The one resource it opens, such as `https://example.com/mcp`, when an authorization server bound it to one
    /// (RFC 8707); `None` for a token that opens every route of the application its abilities allow.
    pub resource: Option<String>,
    /// When a client last used it, noted at most once a minute.
    pub last_used_at: Option<Timestamp>,
    /// When it was issued.
    pub created_at: Timestamp,
    /// When it last changed.
    pub updated_at: Timestamp,
}

impl ApiToken {
    /// Whether the token may be used for `ability`, such as `token.can(WRITE_POSTS)`.
    #[must_use]
    pub fn can(&self, ability: Ability) -> bool {
        self.abilities
            .0
            .iter()
            .any(|held| held == ability.name() || held == EVERY_ABILITY)
    }

    /// Whether the token may not be used for `ability`.
    #[must_use]
    pub fn cant(&self, ability: Ability) -> bool {
        !self.can(ability)
    }

    /// Whether the token may do everything, also what the application declares later.
    #[must_use]
    pub fn has_every_ability(&self) -> bool {
        self.abilities.0.iter().any(|held| held == EVERY_ABILITY)
    }

    /// The working token `plain_text` is, as a client presents it, such as to revoke it (RFC 7009); none when it is
    /// misshapen, wrong, expired or revoked. Unlike the guard it doesn't ask after the token's holder, count failed
    /// attempts or note the token as used: limit how often it may be asked where it is.
    ///
    /// ```no_run
    /// # use laravel_rust_api_tokens::ApiToken;
    /// # async fn revoke(form_token: &str) -> laravel::Result<()> {
    /// if let Some(token) = ApiToken::find_token(form_token).await? {
    ///     token.revoke().await?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// When the token can't be read.
    pub async fn find_token(plain_text: &str) -> laravel::Result<Option<Self>> {
        let settings = laravel::resolve::<crate::settings::Settings>().await?;
        let Some(presented) = crate::plain::parse(plain_text, settings.without_checksum) else {
            return Ok(None);
        };
        let Some(token) = ApiToken::stored_under(presented.id).await? else {
            return Ok(None);
        };
        let works = token.has_secret(presented.secret)
            && (presented.has_checksum || token.may_come_without_checksum())
            && !token.is_expired();

        Ok(works.then_some(token))
    }

    /// Whether its time ran out: from the moment of its `expires_at` on, as with a JWT's `exp` (RFC 7519 §4.1.4).
    #[must_use]
    pub fn is_expired(&self) -> bool {
        !self.expires_at.is_future()
    }

    /// Whose it is, as the packages built on this one name a holder, such as `user:5`.
    #[must_use]
    pub fn holder(&self) -> Holder {
        Holder::new(self.holder_type.clone(), self.holder_id)
    }

    /// Whether `holder` holds it.
    #[must_use]
    pub fn is_held_by<H: HasApiTokens>(&self, holder: &H) -> bool {
        self.holder_type == holder.holder_kind()
            && H::Key::try_from(self.holder_id).is_ok_and(|key| key == holder.token_holder_id())
    }

    /// Revokes the token: it stops working at once, and its row is gone. Deleted as a model, so that listeners of
    /// [`Deleted<ApiToken>`](laravel::model::Deleted) hear of it, and told as [`TokensRevoked`] in the same
    /// transaction.
    ///
    /// Returns whether this call revoked it: `false` when it was gone already, such as revoked by another request at
    /// the same moment. A log of who revoked what asks that, in the same transaction, so that two at once leave one
    /// entry.
    ///
    /// # Errors
    ///
    /// When it can't be deleted, or a listener of the event in the transaction fails.
    pub async fn revoke(self) -> laravel::Result<bool> {
        db::transaction(async |_| {
            let Some(token) = ApiToken::query()
                .filter(ApiToken::id.eq(self.id))
                .lock_for_update()
                .first()
                .await?
            else {
                return Ok(false);
            };
            let revoked = TokensRevoked {
                holder_type: token.holder_type.clone(),
                holder_id: token.holder_id,
                tokens: vec![RevokedToken {
                    id: token.id,
                    name: token.name.clone(),
                    resource: token.resource.clone(),
                }],
            };
            token.delete().await?;
            revoked.dispatch().await?;

            Ok(true)
        })
        .await
    }

    /// The tokens of the holder of `kind` with key `id`, newest first.
    pub(crate) async fn held_by(kind: &str, id: i64) -> laravel::Result<Vec<Self>> {
        ApiToken::query()
            .filter(ApiToken::holder_type.eq(kind))
            .filter(ApiToken::holder_id.eq(id))
            .order_by(ApiToken::id.desc())
            .get()
            .await
    }

    /// The token stored under `id`, read once per request however often it is asked for.
    pub(crate) async fn find_once(id: i64) -> laravel::Result<Option<Self>> {
        laravel::once_for(id, async |id| ApiToken::stored_under(id).await).await
    }

    /// The token stored under `id`, never read from a replica: one that lags would let a revoked token in.
    async fn stored_under(id: i64) -> laravel::Result<Option<Self>> {
        ApiToken::query().use_write_connection().find(id).await
    }

    /// Whether a client may send it without its checksum: only when it was issued without one.
    pub(crate) fn may_come_without_checksum(&self) -> bool {
        self.issued_without_checksum
    }

    /// Whether `secret` is this token's. How long the answer takes doesn't tell how much of a guess was right.
    pub(crate) fn has_secret(&self, secret: &str) -> bool {
        self.secret_hash.matches(secret)
    }

    /// Notes that a client used the token, at most once a minute, so that reading doesn't write on every request.
    pub(crate) async fn mark_used(&self) -> laravel::Result<()> {
        let now = laravel::now();
        let recently = now.minus(1.minutes()).timestamp();
        if self.last_used_at.is_some_and(|used| used >= recently) {
            return Ok(());
        }

        // Another request may have noted it since this one read the token.
        ApiToken::query()
            .filter(ApiToken::id.eq(self.id))
            .filter(ApiToken::last_used_at.is_null() | ApiToken::last_used_at.lt(recently))
            .update()
            .last_used_at(now.timestamp())
            .await?;

        Ok(())
    }
}

/// The stored SHA-256 of a secret, in lowercase hex.
///
/// A token's here, a code's or a client secret's in the OAuth package. Its debug output is `SecretHash([removed])`,
/// so a token in a log line shows no hash, as the framework's `PasswordHash` and `RememberToken` do.
#[derive(Clone, PartialEq, Eq, Newtype)]
pub struct SecretHash(String);

impl std::fmt::Debug for SecretHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SecretHash").field(&format_args!("{REMOVED}")).finish()
    }
}

impl SecretHash {
    /// The hash of `secret`, as it is stored and looked up.
    #[must_use]
    pub fn of(secret: &str) -> Self {
        Self(laravel_rust_support::sha256_hex(secret))
    }

    /// Whether `secret` is the one hashed here. How long the answer takes doesn't tell how much of a guess was right.
    #[must_use]
    pub fn matches(&self, secret: &str) -> bool {
        laravel_rust_support::same_hash(&self.0, &Self::of(secret).0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_stored_as_sha256_in_hex() {
        assert_eq!(
            SecretHash::of("abc").0,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(format!("{:?}", SecretHash::of("abc")), "SecretHash([removed])");
        assert!(SecretHash::of("abc").matches("abc"));
        assert!(!SecretHash::of("abc").matches("abd"));
    }
}
