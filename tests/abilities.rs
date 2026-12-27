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

/// Checks that the framework's `token_can` says of the token whether it may administer, read and write posts, in this
/// order, and that its `RequireScopes` lets it in where administering is needed only if it may.
async fn assert_framework_allows(app: &Application, token: &str, allowed: [bool; 3]) {
    app.get("/api/scoped")
        .token(token)
        .await
        .assert_ok()
        .assert_json(json!(allowed));

    let administering = app.get("/api/scoped/admin").token(token).await;
    if allowed[0] {
        administering.assert_ok();
    } else {
        administering.assert_forbidden();
    }
}

#[laravel::test(app = common::create)]
async fn the_frameworks_own_checks_know_what_the_token_may_do(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    let reading = token_for(&ada, &[READ_POSTS]).await?;
    assert_framework_allows(&app, &reading, [false, true, false]).await;

    let nothing = token_for(&ada, &[]).await?;
    assert_framework_allows(&app, &nothing, [false; 3]).await;

    let administering = token_for(&ada, &[ADMINISTER]).await?;
    assert_framework_allows(&app, &administering, [true, false, false]).await;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_frameworks_own_checks_follow_what_the_holder_may_still_give(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;
    let every = ada.create_token("app").every_ability().await?;
    let every = every.plain_text_token.expose();
    assert_framework_allows(&app, every, [true; 3]).await;

    update!(ada { is_admin: false }).await?;

    assert_framework_allows(&app, every, [false, true, true]).await;

    Ok(())
}
