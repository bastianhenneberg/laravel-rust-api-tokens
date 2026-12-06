//! Issuing a token.

use std::fmt;
use std::pin::Pin;

use laravel::db::{self, Driver, Json};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::{Validate, invalid};

use crate::ability::EVERY_ABILITY;
use crate::events::TokenIssued;
use crate::holder::stored_holder_id;
use crate::messages::{ABILITY_NOT_GRANTABLE, LIFETIME_OUT_OF_RANGE, TOO_MANY_TOKENS, UNKNOWN_ABILITY};
use crate::plain::{self, SECRET_LENGTH};
use crate::settings::Settings;
use crate::token::hash;
use crate::{Ability, ApiToken, HasApiTokens};

/// A token's name as its holder gives it: the framework's rules, so its messages are translated like the rest.
#[laravel::input]
#[derive(Debug)]
#[validate(anyone)]
struct TokenName {
    #[validate(
        required,
        max_length(255),
        not_regex(r"[\p{Default_Ignorable_Code_Point}\p{Cc}\p{Cf}\p{Zl}\p{Zp}\x{2800}&&[^\x{200C}\x{200D}]]")
            .message("The :attribute field can't contain control or invisible characters.")
    )]
    name: String,
}

/// A token about to be issued, from [`HasApiTokens::create_token`]; awaiting it issues the token.
///
/// Awaiting it fails under `name` when it is empty, longer than 255 characters or holds control or invisible
/// characters, line separators or characters that show as blank ("The :attribute field can't contain control or
/// invisible characters.") or with [`TOO_MANY_TOKENS`], [`UNKNOWN_ABILITY`] or [`ABILITY_NOT_GRANTABLE`] under
/// `abilities`, [`LIFETIME_OUT_OF_RANGE`] under `expires_in_days`, or when the token can't be stored.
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
        let mut asked = Vec::new();
        for name in &abilities {
            if name == EVERY_ABILITY {
                asked.extend(settings.abilities.iter().copied());
            } else {
                let Some(declared) = settings.abilities.find(name) else {
                    invalid!(abilities => UNKNOWN_ABILITY);
                };
                asked.push(*declared);
            }
        }
        asked.sort_unstable_by_key(Ability::name);
        asked.dedup();
        if crate::holder::granted(self.holder, &asked).await?.len() != asked.len() {
            invalid!(abilities => ABILITY_NOT_GRANTABLE);
        }

        let days = self.days.unwrap_or(settings.lifetime_days);
        if days == 0 || days > settings.max_lifetime_days {
            invalid!(expires_in_days => LIFETIME_OUT_OF_RANGE);
        }

        let holder_type = self.holder.holder_kind();
        let holder_id = stored_holder_id(self.holder)?;
        let expires_at = laravel::now().checked_add(i64::from(days).days())?.timestamp();
        // Two MySQL transactions may deadlock on the gap they both lock; another attempt counts again...
        let (token, secret) = db::transaction_with_attempts(3, async |_| {
            if working_tokens_locked(holder_type, holder_id).await? >= settings.max_tokens_per_holder {
                invalid!(name => TOO_MANY_TOKENS);
            }

            let secret = laravel::str::random(SECRET_LENGTH);
            let token = create!(ApiToken {
                holder_type,
                holder_id,
                name: name.clone(),
                secret_hash: hash(&secret),
                issued_without_checksum: false,
                abilities: Json(abilities.clone()),
                expires_at,
            })
            .await?;
            TokenIssued {
                holder_type: token.holder_type.clone(),
                holder_id: token.holder_id,
                token_id: token.id,
                name: token.name.clone(),
                abilities: token.abilities.0.clone(),
                expires_at: token.expires_at,
            }
            .dispatch()
            .await?;

            Ok((token, secret))
        })
        .await?;
        let plain_text_token = PlainTextToken(plain::compose(&settings.prefix, token.id, &secret));

        Ok(NewAccessToken {
            token,
            plain_text_token,
        })
    }
}

/// How many working tokens the holder of `kind` with key `id` has, counted under a lock that makes everyone else
/// issuing one for them wait until this transaction ends. Postgres takes an advisory lock for the holder, which also
/// holds while they have no token yet; MySQL and MariaDB lock the holder's tokens and the gap where a new one would
/// go; SQLite lets one transaction write at a time.
async fn working_tokens_locked(kind: &str, id: i64) -> laravel::Result<u64> {
    let working = ApiToken::query()
        .filter(ApiToken::holder_type.eq(kind))
        .filter(ApiToken::holder_id.eq(id))
        .filter(ApiToken::expires_at.gt(laravel::now().timestamp()));

    match db::default_connection()?.driver() {
        Driver::Postgres => {
            let key = format!("api_tokens:{kind}:{id}");
            db::query!("SELECT pg_advisory_xact_lock(hashtextextended({key}, 0))")
                .statement()
                .await?;
            working.count().await
        }
        Driver::MySql | Driver::MariaDb => working.lock_for_update().count().await,
        Driver::Sqlite => working.count().await,
    }
}

impl<'a, H: HasApiTokens> IntoFuture for PendingToken<'a, H> {
    type Output = laravel::Result<NewAccessToken>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output> + Send + 'a>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.issue())
    }
}

/// A token just issued, with the one copy of the whole token there will ever be.
#[derive(Debug)]
#[non_exhaustive]
pub struct NewAccessToken {
    /// The token as stored.
    pub token: ApiToken,
    /// The whole token for the client, such as `cm_42_…`. Show it once: it can't be read again.
    pub plain_text_token: PlainTextToken,
}

/// A whole token as its client gets it, such as `cm_42_…`, secret and all.
///
/// It shows only where the code asks for it with [`expose`](Self::expose): its debug output is
/// `PlainTextToken([redacted])`, and it has no `Display` and no `Serialize`, so it reaches no log line, page or JSON
/// by accident.
pub struct PlainTextToken(String);

impl PlainTextToken {
    /// The token as text, to show its holder once or hand to the client.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PlainTextToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PlainTextToken([redacted])")
    }
}
