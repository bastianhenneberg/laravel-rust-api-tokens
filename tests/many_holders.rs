//! Reading and revoking the tokens of many holders at once takes one query, however many holders and kinds. Its own
//! binary, as `db::listen` hears every query of the process.

mod common;
#[path = "common/robot.rs"]
mod robot;

use std::sync::{Arc, Mutex, PoisonError};

use common::{User, token_for};
use laravel::db;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{Ability, HasApiTokens, revoke_tokens_of, token_use_of};
use robot::Robot;

/// One type for two kinds of holder, as an application's enum of users and service accounts is.
#[derive(Debug, Clone)]
enum Someone {
    User(User),
    Robot(Robot),
}

impl HasApiTokens for Someone {
    type Key = i64;

    fn find_token_holder(_kind: &str, _id: i64) -> impl Future<Output = laravel::Result<Option<Self>>> + Send {
        std::future::ready(Ok(None))
    }

    fn holder_kind(&self) -> &'static str {
        match self {
            Someone::User(user) => user.holder_kind(),
            Someone::Robot(robot) => robot.holder_kind(),
        }
    }

    fn token_holder_id(&self) -> i64 {
        match self {
            Someone::User(user) => user.id,
            Someone::Robot(robot) => robot.0.cast_signed(),
        }
    }

    async fn may_use_tokens(&self) -> laravel::Result<bool> {
        match self {
            Someone::User(user) => user.may_use_tokens().await,
            Someone::Robot(robot) => robot.may_use_tokens().await,
        }
    }

    async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
        match self {
            Someone::User(user) => user.may_grant(ability).await,
            Someone::Robot(robot) => robot.may_grant(ability).await,
        }
    }
}

/// What `work` gives, and how many queries it sends.
async fn with_queries<T>(work: impl Future<Output = laravel::Result<T>>) -> laravel::Result<(T, usize)> {
    let queries = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&queries);
    db::listen(move |_query| *counted.lock().unwrap_or_else(PoisonError::into_inner) += 1);
    let done = work.await?;
    let count = *queries.lock().unwrap_or_else(PoisonError::into_inner);

    Ok((done, count))
}

#[laravel::test(app = common::create)]
async fn many_holders_of_several_kinds_take_one_query(_app: Application) -> laravel::Result<()> {
    let mut someone = Vec::new();
    for name in ["Ada", "Bob", "Cleo", "Dan"] {
        let user = User::named(name).await?;
        let robot = Robot::numbered(user.id);
        token_for(&user, &[]).await?;
        user.create_token("two").await?;
        robot.create_token("one").await?;
        someone.extend([Someone::User(user), Someone::Robot(robot)]);
    }

    let (used, queries) = with_queries(token_use_of(&someone)).await?;
    let counts: Vec<u64> = used.iter().map(|used| used.count).collect();
    assert_eq!((counts, queries), (vec![2, 1, 2, 1, 2, 1, 2, 1], 1));

    // Ada and Bob as users, Cleo and Dan as robots...
    let gone = [&someone[0], &someone[2], &someone[5], &someone[7]].map(Clone::clone);
    // In a transaction: the tokens read under a lock, then deleted by key, so the event names exactly those...
    let (revoked, queries) = with_queries(revoke_tokens_of(&gone)).await?;
    assert_eq!((revoked, queries), (6, 4));
    let counts: Vec<u64> = token_use_of(&someone).await?.iter().map(|used| used.count).collect();
    assert_eq!(counts, [0, 1, 0, 1, 2, 0, 2, 0]);

    let (used, queries) = with_queries(token_use_of::<Someone>(&[])).await?;
    assert_eq!((used.len(), queries), (0, 0));
    let (revoked, queries) = with_queries(revoke_tokens_of::<Someone>(&[])).await?;
    assert_eq!((revoked, queries), (0, 0));

    Ok(())
}
