//! Who acts on the package's routes and commands, without the application's holder type in every signature: the
//! provider keeps functions for it that know the type.

use std::future::ready;
use std::pin::Pin;

use laravel::auth::Authenticatable;
use laravel::prelude::*;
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
    standing: Standing,
}

/// Where a holder stood when it was read: what issuing a token for it checks again under its lock.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Standing {
    kind: &'static str,
    may_use_tokens: bool,
    tokens_valid_since: Option<Timestamp>,
}

impl Standing {
    async fn of<H: HasApiTokens>(holder: &H) -> laravel::Result<Self> {
        Ok(Self {
            kind: holder.holder_kind(),
            may_use_tokens: holder.may_use_tokens().await?,
            tokens_valid_since: holder.tokens_valid_since().await?,
        })
    }
}

#[derive(Debug, Clone)]
enum Grantable {
    /// The operator at the console, who may give anything.
    Everything,
    /// The holder's own choice, asked once.
    Only(Vec<&'static str>),
}

impl Acting {
    /// The holder with key `id` that stands as `standing`, for the operator at the console.
    pub(crate) fn by_operator(standing: Standing, id: i64) -> Self {
        Self {
            kind: standing.kind,
            id,
            grantable: Grantable::Everything,
            standing,
        }
    }

    /// Whether a token issued at `created_at` no longer works because the holder's credentials changed after it, as
    /// [`tokens_valid_since`](HasApiTokens::tokens_valid_since) says.
    #[cfg(feature = "ui")]
    pub(crate) fn refuses_tokens_issued_at(&self, created_at: Timestamp) -> bool {
        self.standing.tokens_valid_since.is_some_and(|since| created_at < since)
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

    // The application's holder, held as its own `hold_token_holder` holds it, for issuing a token to check again.
    async fn hold_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        let holders = *laravel::resolve::<Holders>().await?;
        Ok((holders.hold)(kind.to_owned(), id)
            .await?
            .map(|standing| Self::by_operator(standing, id)))
    }

    fn holder_kind(&self) -> &'static str {
        self.kind
    }

    fn token_holder_id(&self) -> i64 {
        self.id
    }

    // Only issuing asks these, of the holder as it was read and as it is held: `find_token_holder` finds none, so no
    // guard does.
    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        ready(Ok(self.standing.may_use_tokens))
    }

    fn tokens_valid_since(&self) -> impl Future<Output = laravel::Result<Option<Timestamp>>> + Send {
        ready(Ok(self.standing.tokens_valid_since))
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
    /// Where the holder stored as kind and key stands, when there is one.
    pub(crate) standing: fn(String, i64) -> Boxed<'static, Option<Standing>>,
    /// The same, with the holder's row held until the transaction ends.
    pub(crate) hold: fn(String, i64) -> Boxed<'static, Option<Standing>>,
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
            standing: |kind, id| Box::pin(standing::<U>(kind, id)),
            hold: |kind, id| Box::pin(held::<U>(kind, id)),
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
        standing: Standing::of(&user).await?,
    }))
}

/// Who the signed-in user of the request is as a holder, without asking what they may give.
async fn signed_in_holder<U: HasApiTokens + Authenticatable>(request: &Request) -> laravel::Result<Option<Holder>> {
    match request.user::<U>().await? {
        Some(user) => Ok(Some(Holder::of(&user)?)),
        None => Ok(None),
    }
}

/// Where the holder stored as `kind` under `id` stands, when there is one.
async fn standing<U: HasApiTokens>(kind: String, id: i64) -> laravel::Result<Option<Standing>> {
    match Holder::new(kind, id).find::<U>().await? {
        Some(holder) => Ok(Some(Standing::of(&holder).await?)),
        None => Ok(None),
    }
}

/// [`standing`], read under the holder's lock.
async fn held<U: HasApiTokens>(kind: String, id: i64) -> laravel::Result<Option<Standing>> {
    match Holder::new(kind, id).hold::<U>().await? {
        Some(holder) => Ok(Some(Standing::of(&holder).await?)),
        None => Ok(None),
    }
}
