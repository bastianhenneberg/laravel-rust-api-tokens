mod common;

use common::{ADMINISTER, READ_POSTS, User, WRITE_POSTS, token_for};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{Ability, HasApiTokens, MISSING_ABILITY, text};
use serde_json::json;
use std::sync::Mutex;

#[laravel::test(app = common::create)]
async fn a_route_needing_any_of_several_abilities_takes_a_token_with_one(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    for abilities in [&[READ_POSTS][..], &[WRITE_POSTS], &[READ_POSTS, WRITE_POSTS]] {
        let token = token_for(&ada, abilities).await?;
        app.get("/api/posts").token(&token).await.assert_ok();
        ada.revoke_tokens().await?;
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_route_needing_all_of_several_abilities_takes_only_a_token_with_all(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let reading = token_for(&ada, &[READ_POSTS]).await?;
    let both = token_for(&ada, &[READ_POSTS, WRITE_POSTS]).await?;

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
    let token = ada.create_token("app").every_ability().await?;

    assert!(token.token.can(Ability::new("anything:at-all", text!("Anything"))));
    assert!(token.token.has_every_ability());
    app.post("/api/posts")
        .token(token.plain_text_token.expose())
        .await
        .assert_ok();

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
async fn a_route_needing_an_ability_the_application_doesnt_declare_says_so(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let token = ada
        .create_token("app")
        .every_ability()
        .await?
        .plain_text_token
        .expose()
        .to_owned();

    app.delete("/api/posts")
        .token(&token)
        .await
        .assert_status(500)
        .assert_see("`posts:delete`");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn can_and_cant_say_what_a_token_may_do(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.create_token("phone").abilities([READ_POSTS]).await?.token;

    assert!(token.can(READ_POSTS));
    assert!(token.cant(WRITE_POSTS));
    assert!(!token.has_every_ability());
    assert!(token.is_held_by(&ada));

    Ok(())
}

/// What the application as it runs in production reported, the error of each failure written out.
static REPORTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The application as it runs in production, reporting into [`REPORTED`].
fn without_debug() -> Application {
    common::configure(common::provider())
        .with_envs([("APP_DEBUG", "false")])
        .with_errors(|errors, _| {
            errors.report_all(|error| REPORTED.lock().unwrap().push(format!("{error:#}")));
        })
        .create()
}

#[laravel::test(app = without_debug)]
async fn outside_debug_mode_the_undeclared_ability_stays_in_the_log(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let token = ada
        .create_token("app")
        .every_ability()
        .await?
        .plain_text_token
        .expose()
        .to_owned();

    app.delete("/api/posts")
        .token(&token)
        .await
        .assert_status(500)
        .assert_dont_see("posts:delete");
    let reported = REPORTED.lock().unwrap().clone();
    assert!(
        reported.iter().any(|error| error.contains("posts:delete")),
        "{reported:?}"
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_loses_an_ability_the_moment_its_holder_may_no_longer_give_it(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let token = token_for(&ada, &[READ_POSTS, ADMINISTER]).await?;
    app.get("/api/admin").token(&token).await.assert_ok();

    update!(ada { is_admin: false }).await?;

    app.get("/api/admin")
        .token(&token)
        .await
        .assert_forbidden()
        .assert_header(
            "www-authenticate",
            r#"Bearer error="insufficient_scope", scope="admin""#,
        )
        .assert_json(json!({ "message": MISSING_ABILITY }));
    app.get("/api/posts").token(&token).await.assert_ok();
    app.get("/api/token")
        .token(&token)
        .await
        .assert_json_path("abilities", json!(["posts:read"]));

    update!(ada { is_admin: true }).await?;
    app.get("/api/admin").token(&token).await.assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_with_every_ability_keeps_only_those_its_holder_may_still_give(
    app: Application,
) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let token = ada
        .create_token("app")
        .every_ability()
        .await?
        .plain_text_token
        .expose()
        .to_owned();
    app.get("/api/token")
        .token(&token)
        .await
        .assert_json_path("abilities", json!(["*"]));

    update!(ada { is_admin: false }).await?;

    app.get("/api/admin").token(&token).await.assert_forbidden();
    app.post("/api/posts").token(&token).await.assert_ok();
    app.get("/api/token")
        .token(&token)
        .await
        .assert_json_path("abilities", json!(["posts:read", "posts:write"]));

    Ok(())
}
