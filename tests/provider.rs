//! What the application chooses on the provider, checked when it boots.

mod common;

use laravel::axum::body::{Body, to_bytes};
use laravel::axum::http::Request;
use laravel::axum::http::header::ACCEPT;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{Abilities, Ability, text};
use tower::ServiceExt;

fn misshapen_prefix() -> Application {
    common::configure(common::provider().prefix("My_App")).create()
}

fn an_ability_declared_twice() -> Application {
    let again = Ability::new("posts:read", text!("Read the posts"));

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

#[laravel::test]
async fn a_misshapen_choice_shows_a_client_no_more_than_a_server_error() -> laravel::Result<()> {
    let app = common::configure(common::provider().prefix("My_App"))
        .with_env("APP_DEBUG", "false")
        .create();
    let request = Request::get("/api/me")
        .header(ACCEPT, "application/json")
        .body(Body::empty())?;

    let response = app.into_router().oneshot(request).await?;

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = to_bytes(response.into_body(), usize::MAX).await?;
    assert_eq!(body, r#"{"message":"Server Error"}"#);

    Ok(())
}
