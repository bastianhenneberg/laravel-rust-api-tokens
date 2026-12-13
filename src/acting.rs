//! Who acts on the package's routes and commands, without the application's holder type in every signature: the
//! provider keeps functions for it that know the type.

use std::future::ready;
use std::pin::Pin;

use laravel::auth::Authenticatable;
use laravel::prelude::*;
#[cfg(feature = "ui")]
use laravel::time::Timestamp;

use crate::settings::Settings;
use crate::{Ability, HasApiTokens, Holder};

type Boxed<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;

/// A holder as the package's routes and commands need it: whose tokens, and which abilities they may give.
#[derive(Debug, Clone)]
pub(crate) struct Acting {
    kind: &'static str,
    id: i64,
    grantable: Grantable,
    #[cfg(feature = "ui")]
    tokens_valid_since: Option<Timestamp>,
}

#[derive(Debug, Clone)]
enum Grantable {
    /// The operator at the console, who may give anything.
    Everything,
    /// The holder's own choice, asked once.
    Only(Vec<&'static str>),
}

impl Acting {
    /// The holder of `kind` with key `id`, for the operator at the console.
    pub(crate) fn by_operator(kind: &'static str, id: i64) -> Self {
        Self {
            kind,
            id,
            grantable: Grantable::Everything,
            #[cfg(feature = "ui")]
            tokens_valid_since: None,
        }
    }

    /// Whether a token issued at `created_at` no longer works because the holder's credentials changed after it, as
    /// [`tokens_valid_since`](HasApiTokens::tokens_valid_since) says.
    #[cfg(feature = "ui")]
    pub(crate) fn refuses_tokens_issued_at(&self, created_at: Timestamp) -> bool {
        self.tokens_valid_since.is_some_and(|since| created_at < since)
    }

    /// Whether the holder may give a token `ability`.
    pub(crate) fn may_give(&self, ability: &str) -> bool {
        match &self.grantable {
            Grantable::Everything => true,
            Grantable::Only(names) => names.contains(&ability),
        }
    }
}

impl HasApiTokens for Acting {
    type Key = i64;

    fn find_token_holder(_kind: &str, _id: i64) -> impl Future<Output = laravel::Result<Option<Self>>> + Send {
        ready(Ok(None))
    }

    fn holder_kind(&self) -> &'static str {
        self.kind
    }

    fn token_holder_id(&self) -> i64 {
        self.id
    }

    // No token is ever its holder's: `find_token_holder` finds none, so no guard asks this.
    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        ready(Ok(false))
    }

    fn may_grant(&self, ability: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
        ready(Ok(self.may_give(ability.name())))
    }
}

/// The functions that know the application's holder type.
#[derive(Clone, Copy)]
pub(crate) struct Holders {
    pub(crate) signed_in: for<'a> fn(&'a Request) -> Boxed<'a, Option<Acting>>,
    pub(crate) signed_in_holder: for<'a> fn(&'a Request) -> Boxed<'a, Option<Holder>>,
    pub(crate) kind_exists: fn(String, i64) -> Boxed<'static, Option<&'static str>>,
}

impl std::fmt::Debug for Holders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Holders")
    }
}

impl Holders {
    pub(crate) fn of<U: HasApiTokens + Authenticatable>() -> Self {
        Self {
            signed_in: |request| Box::pin(signed_in::<U>(request)),
            signed_in_holder: |request| Box::pin(signed_in_holder::<U>(request)),
            kind_exists: |kind, id| Box::pin(existing::<U>(kind, id)),
        }
    }
}

/// The signed-in user of the request, with the abilities they may give a token.
async fn signed_in<U: HasApiTokens + Authenticatable>(request: &Request) -> laravel::Result<Option<Acting>> {
    let Some(user) = request.user::<U>().await? else {
        return Ok(None);
    };
    let settings = laravel::resolve::<Settings>().await?;
    let grantable = user
        .grantable(settings.abilities.iter().copied().collect())
        .await?
        .iter()
        .map(Ability::name)
        .collect();

    Ok(Some(Acting {
        kind: user.holder_kind(),
        id: crate::stored_holder_id(&user)?,
        grantable: Grantable::Only(grantable),
        #[cfg(feature = "ui")]
        tokens_valid_since: user.tokens_valid_since().await?,
    }))
}

/// Who the signed-in user of the request is as a holder, without asking what they may give.
async fn signed_in_holder<U: HasApiTokens + Authenticatable>(request: &Request) -> laravel::Result<Option<Holder>> {
    match request.user::<U>().await? {
        Some(user) => Ok(Some(Holder::of(&user)?)),
        None => Ok(None),
    }
}

/// The kind of the holder stored as `kind` under `id`, when there is one.
async fn existing<U: HasApiTokens>(kind: String, id: i64) -> laravel::Result<Option<&'static str>> {
    Ok(Holder::new(kind, id)
        .find::<U>()
        .await?
        .map(|holder| holder.holder_kind()))
}
