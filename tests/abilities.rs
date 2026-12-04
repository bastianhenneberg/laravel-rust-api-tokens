mod common;

use common::{READ_POSTS, User, WRITE_POSTS, token_for};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{EVERY_ABILITY, HasApiTokens, MISSING_ABILITY};
use serde_json::json;

#[laravel::test(app = common::create)]
async fn a_route_needing_any_of_several_abilities_takes_a_token_with_one(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    for abilities in [
        &[READ_POSTS.name][..],
        &[WRITE_POSTS.name],
        &[READ_POSTS.name, WRITE_POSTS.name],
    ] {
        let token = token_for(&ada, abilities).await?;
        app.get("/api/posts").token(&token).await.assert_ok();
        ada.revoke_tokens().await?;
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_route_needing_all_of_several_abilities_takes_only_a_token_with_all(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let reading = token_for(&ada, &[READ_POSTS.name]).await?;
    let both = token_for(&ada, &[READ_POSTS.name, WRITE_POSTS.name]).await?;

    app.post("/api/posts")
        .token(&reading)
        .await
        .assert_forbidden()
        .assert_header(
            "www-authenticate",
            r#"Bearer error="insufficient_scope", scope="posts:read posts:write""#,
        )
        .assert_json(json!({ "message": MISSING_ABILITY }));
    app.post("/api/posts").token(&both).await.assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_without_abilities_opens_only_routes_that_need_none(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;

    app.get("/api/me").token(&token).await.assert_ok();
    app.get("/api/posts")
        .token(&token)
        .await
        .assert_forbidden()
        .assert_header(
            "www-authenticate",
            r#"Bearer error="insufficient_scope", scope="posts:read posts:write""#,
        );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_with_every_ability_opens_every_route(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let token = ada.create_token("app").abilities([EVERY_ABILITY]).await?;

    assert!(token.token.can("anything:at-all"));
    app.post("/api/posts").token(&token.plain_text_token).await.assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_route_needing_abilities_asks_a_request_without_a_token_for_one(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    app.get("/api/posts")
        .acting_as(&ada)
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Bearer");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn can_and_cant_say_what_a_token_may_do(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.create_token("phone").abilities([READ_POSTS.name]).await?.token;

    assert!(token.can("posts:read"));
    assert!(token.cant("posts:write"));
    assert!(token.is_held_by(&ada));

    Ok(())
}
