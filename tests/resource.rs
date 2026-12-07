mod common;

use common::{READ_POSTS, RESOURCE, User};
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;
use laravel_rust_api_tokens::{HasApiTokens, LIFETIME_OUT_OF_RANGE, TOO_MANY_TOKENS};

/// The first message under `field` of a refused token; none when it was issued.
fn refusal(result: laravel::Result<impl std::fmt::Debug>, field: &str) -> Option<String> {
    result
        .err()?
        .downcast_ref::<InvalidInput>()?
        .errors()
        .get(field)?
        .first()
        .cloned()
}

#[laravel::test(app = common::create)]
async fn a_token_may_work_for_minutes_up_to_the_longest_lifetime(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;

    let hour = ada.create_token("agent").expires_in_minutes(60).await?;
    assert_eq!(hour.token.expires_at, laravel::now().plus(60.minutes()).timestamp());
    let longest = ada.create_token("agent").expires_in_minutes(365 * 24 * 60).await?;
    assert_eq!(longest.token.expires_at, laravel::now().plus(365.days()).timestamp());

    for minutes in [0, 365 * 24 * 60 + 1] {
        let refused = ada.create_token("agent").expires_in_minutes(minutes).await;
        assert_eq!(
            refusal(refused, "expires_in_minutes").as_deref(),
            Some(LIFETIME_OUT_OF_RANGE)
        );
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_bound_to_a_resource_opens_that_resource_alone(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bound = ada
        .create_token("agent")
        .abilities([READ_POSTS])
        .for_resource(RESOURCE)
        .await?;
    assert_eq!(bound.token.resource.as_deref(), Some(RESOURCE));
    let bound = bound.plain_text_token.expose().to_owned();

    app.get("/api/resource")
        .token(&bound)
        .await
        .assert_ok()
        .assert_see("Ada");
    // The guard of the application's other routes refuses it as any token that doesn't work...
    app.get("/api/me")
        .token(&bound)
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", r#"Bearer error="invalid_token""#);
    app.get("/api/posts").token(&bound).await.assert_unauthorized();

    // ...and so does the resource a token bound to another one.
    let elsewhere = ada
        .create_token("agent")
        .for_resource("https://example.com/api/resource/")
        .await?;
    app.get("/api/resource")
        .token(elsewhere.plain_text_token.expose())
        .await
        .assert_unauthorized();

    // A token bound to nothing opens the resource as it opens every route.
    let unbound = common::token_for(&ada, &[READ_POSTS]).await?;
    app.get("/api/resource").token(&unbound).await.assert_ok();
    app.get("/api/me").token(&unbound).await.assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn tokens_bound_to_a_resource_dont_count_toward_a_holders_tokens(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    for _ in 0..3 {
        ada.create_token("agent").for_resource(RESOURCE).await?;
    }

    // The test application allows three tokens: three of her own still fit beside the bound ones.
    for _ in 0..3 {
        ada.create_token("phone").await?;
    }
    let refused = ada.create_token("phone").await;
    assert_eq!(refusal(refused, "name").as_deref(), Some(TOO_MANY_TOKENS));
    ada.create_token("agent").for_resource(RESOURCE).await?;
    assert_eq!(ada.tokens().await?.len(), 7);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_is_found_by_its_plain_text_only_while_it_works(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issued = ada.create_token("agent").expires_in_minutes(1).await?;
    let plain = issued.plain_text_token.expose().to_owned();

    let found = laravel_rust_api_tokens::ApiToken::find_token(&plain).await?;
    assert_eq!(found.map(|token| token.id), Some(issued.token.id));

    // A changed secret keeps its shape but isn't the token; a cut one has no checksum...
    let mut wrong = plain.clone();
    let last = wrong.len() - 10;
    wrong.replace_range(last..=last, if &plain[last..=last] == "A" { "B" } else { "A" });
    assert!(laravel_rust_api_tokens::ApiToken::find_token(&wrong).await?.is_none());
    assert!(
        laravel_rust_api_tokens::ApiToken::find_token(&plain[..plain.len() - 6])
            .await?
            .is_none()
    );
    assert!(
        laravel_rust_api_tokens::ApiToken::find_token("nonsense")
            .await?
            .is_none()
    );

    app.travel(2.minutes());
    assert!(laravel_rust_api_tokens::ApiToken::find_token(&plain).await?.is_none());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_a_bound_token_tells_its_resource(_app: Application) -> laravel::Result<()> {
    let events = laravel::event::fake().only::<laravel_rust_api_tokens::events::TokensRevoked>();
    let ada = User::named("Ada").await?;
    ada.create_token("agent").for_resource(RESOURCE).await?;
    ada.create_token("laptop").await?;

    ada.revoke_tokens().await?;

    let revoked = events.dispatched::<laravel_rust_api_tokens::events::TokensRevoked>();
    let resources: Vec<Option<&str>> = revoked[0]
        .tokens
        .iter()
        .map(|token| token.resource.as_deref())
        .collect();
    assert_eq!(resources, [Some(RESOURCE), None]);

    Ok(())
}
