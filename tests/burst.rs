//! Tokens sent at once, counted by the queries they cost. Its own binary, as `db::listen` hears every query.

#[path = "common/checksum.rs"]
mod checksum;
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use checksum::checksummed;
use common::{SLOW_LOOKUP_BEGUN, User, token_for};
use laravel::task;
use laravel::testing::prelude::*;

async fn me(app: &Application, token: &str, address: [u8; 4]) -> u16 {
    app.get("/api/me").token(token).with_ip(address).await.status().as_u16()
}

/// Counts the lookups of tokens from here on.
fn count_lookups() -> Arc<AtomicUsize> {
    let lookups = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&lookups);
    laravel::db::listen(move |query| {
        if query.sql.to_lowercase().starts_with("select") && query.sql.contains("api_tokens") {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });

    lookups
}

#[laravel::test(app = common::create)]
async fn guesses_sent_at_once_are_looked_up_only_as_many_at_once_as_allowed(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    let lookups = count_lookups();
    // Guesses with a checksum that fits, so each would be looked up...
    let guesses = |count: usize| vec![checksummed("test", "999999", &"A".repeat(40)); count];

    // A guess keeps its place among the lookups, so no more than 100 are looked up, and those over it get 429...
    let statuses = task::map(guesses(200), 200, async |guess: String| {
        Ok::<_, laravel::Error>(me(&app, &guess, [203, 0, 113, 7]).await)
    })
    .await?;
    let looked_up = lookups.load(Ordering::SeqCst);
    assert!((30..=100).contains(&looked_up), "{looked_up}");
    // A guess whose failure can't be counted in the crowd gets 429 after its lookup, not 401...
    assert!(
        statuses.iter().all(|status| [401, 429].contains(status)),
        "{statuses:?}"
    );
    assert!(statuses.iter().filter(|status| **status == 401).count() <= looked_up);

    // ...and once 30 have failed, nothing more is looked up, not even a working token...
    let statuses = task::map(guesses(50), 50, async |guess: String| {
        Ok::<_, laravel::Error>(me(&app, &guess, [203, 0, 113, 7]).await)
    })
    .await?;
    assert!(statuses.iter().all(|status| *status == 429));
    assert_eq!(me(&app, &token, [203, 0, 113, 7]).await, 429);
    assert_eq!(lookups.load(Ordering::SeqCst), looked_up);

    // ...and every failure counted, so a minute later the address still waits...
    app.travel(61.seconds());
    assert_eq!(me(&app, &token, [203, 0, 113, 7]).await, 429);
    assert_eq!(lookups.load(Ordering::SeqCst), looked_up);

    // ...while another address goes on as before.
    assert_eq!(me(&app, &token, [203, 0, 113, 8]).await, 200);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn guesses_trickling_in_a_few_at_a_time_stay_within_the_limit_over_time(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let lookups = count_lookups();
    let guesses = vec![checksummed("test", "999999", &"A".repeat(40)); 5];

    // Five at once every two seconds for two minutes: the limit gives one attempt back every two seconds, so what
    // slips in together must be made up for by waiting, or 300 would be looked up...
    for _ in 0..60 {
        task::map(guesses.clone(), 5, async |guess: String| {
            Ok::<_, laravel::Error>(me(&app, &guess, [203, 0, 113, 11]).await)
        })
        .await?;
        app.travel(2.seconds());
    }
    let looked_up = lookups.load(Ordering::SeqCst);
    assert!(looked_up <= 30 + 60 + 5, "{looked_up}");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn working_tokens_sent_at_once_from_one_address_all_get_in(app: Application) -> laravel::Result<()> {
    let mut tokens = Vec::new();
    for n in 0..9 {
        let user = User::named(&format!("User {n}")).await?;
        for _ in 0..3 {
            tokens.push(token_for(&user, &[]).await?);
        }
    }
    let sent: Vec<String> = (0..100).map(|n| tokens[n % tokens.len()].clone()).collect();

    let statuses = task::map(sent, 100, async |token: String| {
        Ok::<_, laravel::Error>(me(&app, &token, [203, 0, 113, 9]).await)
    })
    .await?;
    assert!(statuses.iter().all(|status| *status == 200), "{statuses:?}");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn more_working_tokens_at_once_than_allowed_wait_rather_than_fail(app: Application) -> laravel::Result<()> {
    let mut tokens = Vec::new();
    for n in 0..67 {
        let user = User::named(&format!("User {n}")).await?;
        for _ in 0..3 {
            tokens.push(token_for(&user, &[]).await?);
        }
    }

    // So many at once that the places keep changing under each other: those that get none are told to wait, never an
    // error. A slow machine may let some run into the test application's timeout (503) instead...
    let statuses = task::map(tokens, 201, async |token: String| {
        Ok::<_, laravel::Error>(me(&app, &token, [203, 0, 113, 12]).await)
    })
    .await?;
    assert!(
        statuses.iter().all(|status| [200, 429, 503].contains(status)),
        "{statuses:?}"
    );

    Ok(())
}

fn one_lookup_at_once() -> Application {
    common::configure(common::provider().max_lookups_at_once(1)).create()
}

#[laravel::test(app = one_lookup_at_once)]
async fn a_client_that_goes_away_during_its_lookup_leaves_its_place_free(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let slow = token_for(&User::named("Slow").await?, &[]).await?;
    let ada = token_for(&User::named("Ada").await?, &[]).await?;

    // The client waits until its lookup has its place, then goes away...
    {
        let mut slow = std::pin::pin!(me(&app, &slow, [203, 0, 113, 10]));
        while !SLOW_LOOKUP_BEGUN.load(Ordering::SeqCst) {
            let waited = task::timeout(10.milliseconds(), slow.as_mut()).await;
            assert!(waited.is_err(), "the slow lookup ended, though it waits forever");
        }
    }

    // ...and its place comes back, however long the machine takes to give it back...
    let mut status = me(&app, &ada, [203, 0, 113, 10]).await;
    for _ in 0..500 {
        if status != 429 {
            break;
        }
        task::sleep(10.milliseconds()).await;
        status = me(&app, &ada, [203, 0, 113, 10]).await;
    }
    assert_eq!(status, 200);

    // ...as does each lookup that ends.
    assert_eq!(me(&app, &ada, [203, 0, 113, 10]).await, 200);
    assert_eq!(me(&app, &ada, [203, 0, 113, 10]).await, 200);

    Ok(())
}
