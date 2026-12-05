//! On its own, as `db::listen` hears every query of the process: no other test may count along.

#[path = "common/checksum.rs"]
mod checksum;
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use checksum::checksummed;
use common::{User, token_for};
use laravel::testing::prelude::*;

#[laravel::test(app = common::create)]
async fn guesses_arriving_at_once_are_looked_up_only_within_the_limit(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    let lookups = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&lookups);
    laravel::db::listen(move |query| {
        if query.sql.to_lowercase().starts_with("select") && query.sql.contains("api_tokens") {
            counted.fetch_add(1, Ordering::SeqCst);
        }
    });

    // 199 guesses with a checksum that fits, so each would be looked up, and a working token last, all at once...
    let guess = checksummed("test", "999999", &"A".repeat(40));
    let tokens: Vec<&str> = std::iter::repeat_n(guess.as_str(), 199)
        .chain([token.as_str()])
        .collect();
    let statuses = laravel::task::map(tokens, 200, async |presented| {
        let response = app.get("/api/me").token(presented).with_ip([203, 0, 113, 7]).await;
        Ok::<_, laravel::Error>(response.status().as_u16())
    })
    .await?;

    // The working token may take a place among the first 30 and give it back to a guess still waiting, or arrive
    // after them: either way no more than 30 guesses are looked up, and nothing past the limit...
    let (guesses, working) = statuses.split_at(199);
    let failed = guesses.iter().filter(|status| **status == 401).count();
    let worked = usize::from(working == [200]);
    assert!(working == [200] || working == [429], "{working:?}");
    assert_eq!(guesses.iter().filter(|status| **status == 429).count(), 199 - failed);
    assert!(
        failed <= 30 && failed + worked >= 30,
        "{failed} failed, {worked} worked"
    );
    assert_eq!(lookups.load(Ordering::SeqCst), failed + worked);

    Ok(())
}
