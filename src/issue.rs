//! Issuing a token.

use std::fmt;
use std::pin::Pin;

use laravel::db::Json;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::{Validate, invalid};

use crate::ability::EVERY_ABILITY;
use crate::holder::stored_key;
use crate::plain::{self, SECRET_LENGTH};
use crate::settings::Settings;
use crate::token::hash;
use crate::{Ability, ApiToken, HasApiTokens};

/// The error under `name` when the holder already has as many working tokens as allowed. Translate it by this text.
pub const TOO_MANY_TOKENS: &str = "There are as many tokens as allowed. Revoke one first.";

/// The error under `abilities` for one the application doesn't declare. Translate it by this text.
pub const UNKNOWN_ABILITY: &str = "This ability doesn't exist.";

/// The error under `abilities` for one the holder may not give a token. Translate it by this text.
pub const ABILITY_NOT_GRANTABLE: &str = "You may not give a token this ability.";

/// The error under `expires_in_days` when it is 0 or more than the application allows. Translate it by this text.
pub const LIFETIME_OUT_OF_RANGE: &str = "Choose a lifetime the application allows.";

/// A token's name as its holder gives it: the framework's rules, so its messages are translated like the rest.
#[laravel::input]
#[derive(Debug)]
#[validate(anyone)]
struct TokenName {
    #[validate(
        required,
        max_length(255),
        not_regex(r"[\p{Cc}\p{Cf}&&[^\x{200C}\x{200D}]]")
            .message("The :attribute field can't contain control or invisible characters.")
    )]
    name: String,
}

/// A token about to be issued, from [`HasApiTokens::create_token`]; awaiting it issues the token.
///
/// Awaiting it fails under `name` when it is empty, longer than 255 characters or holds control or invisible
/// characters ("The :attribute field can't contain control or invisible characters.") or with [`TOO_MANY_TOKENS`],
/// [`UNKNOWN_ABILITY`] or [`ABILITY_NOT_GRANTABLE`] under `abilities`, [`LIFETIME_OUT_OF_RANGE`] under
/// `expires_in_days`, or when the token can't be stored.
#[derive(Debug)]
#[must_use = "a token is issued only when awaited"]
pub struct PendingToken<'a, H> {
    holder: &'a H,
    name: String,
    abilities: Vec<String>,
    days: Option<u16>,
}

impl<'a, H: HasApiTokens> PendingToken<'a, H> {
    pub(crate) fn new(holder: &'a H, name: String) -> Self {
        Self {
            holder,
            name,
            abilities: Vec::new(),
            days: None,
        }
    }

    /// What the token may be used for, such as `[READ_POSTS]`, among the abilities the application declares.
    /// Without abilities it opens only routes that ask for none.
    pub fn abilities(mut self, abilities: impl IntoIterator<Item = Ability>) -> Self {
        self.abilities
            .extend(abilities.into_iter().map(|ability| ability.name().to_owned()));
        self
    }

    /// The abilities named in a form, a JSON body or on the console, such as `["posts:read"]`; `*` stands for
    /// every ability. A name the application doesn't declare fails with [`UNKNOWN_ABILITY`].
    pub fn abilities_named(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.abilities.extend(names.into_iter().map(Into::into));
        self
    }

    /// Every ability, also those the application declares later, such as for a mobile app that does everything its
    /// user does. Only a holder who may give every declared ability may give it.
    pub fn every_ability(mut self) -> Self {
        self.abilities.push(EVERY_ABILITY.to_owned());
        self
    }

    /// How many days the token works, at most as many as the application allows. Without it, as many as the
    /// application gives a token unless asked otherwise.
    pub fn expires_in_days(self, days: u16) -> Self {
        Self {
            days: Some(days),
            ..self
        }
    }

    async fn issue(self) -> laravel::Result<NewAccessToken> {
        let settings = laravel::resolve::<Settings>().await?;
        let checked = TokenName {
            name: self.name.trim().to_owned(),
        };
        checked.validate().await?;
        let name = checked.name;

        let mut abilities = self.abilities;
        abilities.sort();
        abilities.dedup();
        for ability in &abilities {
            let grantable = if ability == EVERY_ABILITY {
                may_grant_all(self.holder, &settings).await?
            } else {
                let Some(declared) = settings.abilities.find(ability) else {
                    invalid!(abilities => UNKNOWN_ABILITY);
                };
                self.holder.may_grant(declared).await?
            };
            if !grantable {
                invalid!(abilities => ABILITY_NOT_GRANTABLE);
            }
        }

        let days = self.days.unwrap_or(settings.lifetime_days);
        if days == 0 || days > settings.max_lifetime_days {
            invalid!(expires_in_days => LIFETIME_OUT_OF_RANGE);
        }

        let holder_id = stored_key(self.holder)?;
        let now = laravel::now();
        let working = ApiToken::query()
            .filter(ApiToken::holder_type.eq(self.holder.holder_kind()))
            .filter(ApiToken::holder_id.eq(holder_id))
            .filter(ApiToken::expires_at.gt(now.timestamp()))
            .count()
            .await?;
        if working >= settings.max_tokens_per_holder {
            invalid!(name => TOO_MANY_TOKENS);
        }

        let secret = laravel::str::random(SECRET_LENGTH);
        let token = create!(ApiToken {
            holder_type: self.holder.holder_kind(),
            holder_id,
            name,
            secret_hash: hash(&secret),
            abilities: Json(abilities),
            expires_at: now.checked_add(i64::from(days).days())?.timestamp(),
        })
        .await?;
        let plain_text_token = plain::compose(&settings.prefix, token.id, &secret);

        Ok(NewAccessToken {
            token,
            plain_text_token,
        })
    }
}

/// Whether `holder` may give a token every ability the application declares.
pub(crate) async fn may_grant_all(holder: &impl HasApiTokens, settings: &Settings) -> laravel::Result<bool> {
    for ability in settings.abilities.iter() {
        if !holder.may_grant(ability).await? {
            return Ok(false);
        }
    }

    Ok(true)
}

impl<'a, H: HasApiTokens> IntoFuture for PendingToken<'a, H> {
    type Output = laravel::Result<NewAccessToken>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.issue())
    }
}

/// A token just issued, with the one copy of the whole token there will ever be.
#[non_exhaustive]
pub struct NewAccessToken {
    /// The token as stored.
    pub token: ApiToken,
    /// The whole token for the client, such as `cm_42_…`. Show it once: it can't be read again.
    pub plain_text_token: String,
}

impl fmt::Debug for NewAccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewAccessToken")
            .field("token", &self.token)
            .field("plain_text_token", &"[hidden]")
            .finish()
    }
}
