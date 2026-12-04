//! What the application chooses on the provider, checked when it boots.

mod common;

use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{Abilities, Ability};

fn misshapen_prefix() -> Application {
    common::configure(common::provider().prefix("My_App")).create()
}

fn an_ability_declared_twice() -> Application {
    let again = Ability::new("posts:read", "Read the posts");

    common::configure(common::provider().abilities(Abilities::new([common::READ_POSTS, again]))).create()
}

fn lifetime_beyond_the_longest() -> Application {
    common::configure(common::provider().lifetime_in_days(400)).create()
}

#[laravel::test(app = misshapen_prefix)]
#[should_panic(expected = "The token prefix `My_App` must be 1 to 16 lowercase letters and digits.")]
fn an_application_with_a_misshapen_prefix_doesnt_boot(_app: Application) {}

#[laravel::test(app = an_ability_declared_twice)]
#[should_panic(expected = "The ability `posts:read` is declared twice.")]
fn an_application_declaring_an_ability_twice_doesnt_boot(_app: Application) {}

#[laravel::test(app = lifetime_beyond_the_longest)]
#[should_panic(expected = "A token's lifetime, 400 days, must be at least 1 and at most the longest, 365 days.")]
fn an_application_whose_tokens_would_outlive_the_longest_lifetime_doesnt_boot(_app: Application) {}

#[laravel::test(app = common::create)]
async fn an_application_with_sensible_choices_boots(app: Application) -> laravel::Result<()> {
    let ada = common::User::named("Ada").await?;
    let token = common::token_for(&ada, &[]).await?;

    app.get("/api/me").await.assert_unauthorized();
    app.get("/api/me").token(&token).await.assert_ok();

    Ok(())
}
