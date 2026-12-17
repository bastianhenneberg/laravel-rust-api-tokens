//! The console commands, which look after tokens without any page.

mod common;

use common::{READ_POSTS, User, token_for};
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};

#[laravel::test(app = common::create)]
async fn a_token_is_issued_listed_and_revoked(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    let issued = app
        .command(&format!(
            "api-tokens:issue {} Deployment --ability posts:read --ability admin --days 7",
            ada.id
        ))
        .await;
    issued
        .assert_successful()
        .assert_error_output_contains("It is shown only now");
    let token = ApiToken::query().first_or_fail().await?;
    // The operator may give what the user couldn't.
    assert_eq!(token.abilities.0, ["admin", "posts:read"]);
    let plain = issued.output().trim().to_owned();
    assert!(plain.starts_with(&format!("test_{}_", token.id)), "{plain}");
    app.get("/api/posts").token(&plain).await.assert_ok();

    app.command(&format!("api-tokens:list {}", ada.id))
        .await
        .assert_successful()
        .assert_output_contains("Deployment")
        .assert_output_contains("admin, posts:read");

    app.command(&format!("api-tokens:revoke {}", token.id))
        .await
        .assert_successful()
        .assert_error_output_contains(&format!("Token {} revoked.", token.id));
    app.assert_model_missing(&token).await;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_unknown_holder_or_ability_issues_nothing(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    app.command("api-tokens:issue 999999 Deployment")
        .await
        .assert_failed()
        .assert_error_output_contains("There is no holder of kind `user` with the id 999999.");
    app.command(&format!("api-tokens:issue {} Deployment --kind robot", ada.id))
        .await
        .assert_failed()
        .assert_error_output_contains("There is no holder of kind `robot`");
    app.command(&format!(
        "api-tokens:issue {} Deployment --ability posts:delete",
        ada.id
    ))
    .await
    .assert_failed();
    app.command(&format!("api-tokens:issue {} Deployment --days 400", ada.id))
        .await
        .assert_failed();
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn every_token_of_a_holder_is_revoked_and_old_ones_pruned(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let phone = token_for(&ada, &[]).await?;
    ada.create_token("laptop").abilities([READ_POSTS]).await?;
    bob.create_token("phone").expires_in_days(1).await?;

    app.command(&format!("api-tokens:revoke-all {} --kind usr", ada.id))
        .await
        .assert_failed()
        .assert_error_output_contains(&format!("There is no holder of kind `usr` with the id {}.", ada.id));
    app.command("api-tokens:revoke-all 999999")
        .await
        .assert_failed()
        .assert_error_output_contains("There is no holder of kind `user` with the id 999999.");
    assert_eq!(ada.tokens().await?.len(), 2);

    app.command(&format!("api-tokens:revoke-all {}", ada.id))
        .await
        .assert_successful()
        .assert_error_output_contains("2 tokens revoked.");
    assert!(ada.tokens().await?.is_empty());
    app.get("/api/me").token(&phone).await.assert_unauthorized();

    app.travel(3.days());
    app.command("api-tokens:prune-expired")
        .await
        .assert_successful()
        .assert_error_output_contains("1 expired tokens deleted.");
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

/// The package's pruning in the schedule, as `schedule:list --json` shows it.
async fn scheduled_pruning(app: &Application) -> laravel::Result<Option<serde_json::Value>> {
    let listed = app.command("schedule:list --json").await;
    listed.assert_successful();
    let tasks: Vec<serde_json::Value> = serde_json::from_str(listed.output().trim())?;

    Ok(tasks.into_iter().find(|task| {
        task["command"]
            .as_str()
            .is_some_and(|command| command.ends_with(" api-tokens:prune-expired"))
    }))
}

// The scheduler runs a task deep in its own frames, which in a debug build take most of a test thread's 2 MiB: the
// pruning has to run in a task of its own to get through.
#[laravel::test(app = common::create)]
async fn the_scheduler_deletes_expired_tokens_when_it_is_due(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    ada.create_token("expired").expires_in_days(1).await?;
    let working = ada.create_token("working").expires_in_days(30).await?.token;

    app.travel_to((laravel::now() + 3.days()).in_tz("UTC")?.start_of_day()? + 3.hours() + 17.minutes());
    app.command("schedule:run").await.assert_successful();

    let left: Vec<i64> = ApiToken::query()
        .get()
        .await?
        .into_iter()
        .map(|token| token.id)
        .collect();
    assert_eq!(left, [working.id]);

    Ok(())
}

fn pruning_later() -> Application {
    common::configure(common::provider().keep_expired_for(2.days()).prune_daily_at("05:05")).create()
}

#[laravel::test(app = common::create)]
async fn the_package_prunes_expired_tokens_every_day_on_one_runner(app: Application) -> laravel::Result<()> {
    let pruning = scheduled_pruning(&app).await?.unwrap();

    assert_eq!(pruning["expression"], "17 3 * * *");
    assert_eq!(pruning["on_one_server"], true);

    Ok(())
}

#[laravel::test(app = pruning_later)]
async fn the_pruning_keeps_the_time_and_the_age_the_application_set(app: Application) -> laravel::Result<()> {
    let pruning = scheduled_pruning(&app).await?.unwrap();
    assert_eq!(pruning["expression"], "5 5 * * *");

    let ada = User::named("Ada").await?;
    ada.create_token("short").expires_in_days(1).await?;
    ada.create_token("long").expires_in_days(30).await?;

    app.travel(2.days().hours(12));
    app.command("api-tokens:prune-expired")
        .await
        .assert_successful()
        .assert_error_output_contains("0 expired tokens deleted.");
    app.command("api-tokens:prune-expired --hours 24")
        .await
        .assert_successful()
        .assert_error_output_contains("1 expired tokens deleted.");
    assert_eq!(ada.tokens().await?[0].name, "long");

    Ok(())
}

#[laravel::test(app = pruning_later)]
async fn the_pruning_deletes_tokens_expired_longer_than_the_application_keeps_them(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    ada.create_token("short").expires_in_days(1).await?;
    ada.create_token("long").expires_in_days(30).await?;

    app.travel(3.days().hours(1));
    app.command("api-tokens:prune-expired")
        .await
        .assert_successful()
        .assert_error_output_contains("1 expired tokens deleted.");
    assert_eq!(ada.tokens().await?[0].name, "long");

    Ok(())
}
