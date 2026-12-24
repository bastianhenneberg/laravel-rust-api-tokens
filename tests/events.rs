//! What the package tells the application's listeners when tokens are issued and revoked.

mod common;
#[path = "common/robot.rs"]
mod robot;

use common::{READ_POSTS, User, WRITE_POSTS, token_for};
use laravel::event::{self, Event};
use laravel::model::Deleted;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::events::{TokenHolderDeleted, TokenIssued, TokensRevoked};
use laravel_rust_api_tokens::{ApiToken, HasApiTokens, Holder, prune_expired, revoke_tokens_held_by, revoke_tokens_of};
use robot::Robot;

fn revoked(events: &event::EventFake) -> Vec<(String, i64, Vec<String>)> {
    events
        .dispatched::<TokensRevoked>()
        .iter()
        .map(|event| {
            let names = event.tokens.iter().map(|token| token.name.clone()).collect();
            (event.holder_type.clone(), event.holder_id, names)
        })
        .collect()
}

/// Whether the listener's error undid the change.
fn undone(result: laravel::Result<impl Sized>) -> bool {
    result.is_err_and(|error| error.to_string().contains("the listener refuses"))
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

#[laravel::test(app = common::create)]
async fn issuing_tells_what_the_token_is_without_its_secret(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    let events = event::fake();

    let issued = ada
        .create_token("iPhone")
        .abilities([WRITE_POSTS, READ_POSTS])
        .expires_in_days(7)
        .await?;

    let told = events.dispatched::<TokenIssued>();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].holder_type, "user");
    assert_eq!(told[0].holder_id, ada.id);
    assert_eq!(told[0].token_id, issued.token.id);
    assert_eq!(told[0].name, "iPhone");
    assert_eq!(told[0].abilities, ["posts:read", "posts:write"]);
    assert_eq!(told[0].expires_at, issued.token.expires_at);
    let plain = issued.plain_text_token.expose();
    let secret = plain.rsplit('_').next().unwrap_or(plain);
    assert!(!format!("{:?}", *told[0]).contains(secret));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn every_way_of_revoking_tells_the_tokens_of_each_holder(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let robot = Robot::numbered(ada.id);
    let phone = ada.create_token("Phone").await?.token;
    ada.create_token("Laptop").await?;
    ada.create_token("Watch").await?;
    token_for(&bob, &[READ_POSTS]).await?;
    robot.create_token("Arm").await?;
    let events = event::fake();

    assert!(phone.clone().revoke().await?);
    assert!(!phone.revoke().await?, "it was gone already");
    ada.revoke_tokens().await?;
    ada.revoke_tokens().await?;
    revoke_tokens_held_by(&Holder::new("robot", robot.0.cast_signed())).await?;
    revoke_tokens_of(std::slice::from_ref(&bob)).await?;

    assert_eq!(
        revoked(&events),
        [
            ("user".to_owned(), ada.id, names(&["Phone"])),
            ("user".to_owned(), ada.id, names(&["Laptop", "Watch"])),
            ("robot".to_owned(), ada.id, names(&["Arm"])),
            ("user".to_owned(), bob.id, names(&["test"])),
        ]
    );
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_a_holder_by_kind_and_key_leaves_another_kind_with_the_same_key(
    _app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let robot = Robot::numbered(ada.id);
    let phone = ada.create_token("Phone").await?.token;
    robot.create_token("Arm").await?;
    let events = event::fake();

    let revoked_count = revoke_tokens_held_by(&Holder::new("robot", robot.0.cast_signed())).await?;

    assert_eq!(revoked_count, 1);
    assert_eq!(revoked(&events), [("robot".to_owned(), ada.id, names(&["Arm"]))]);
    let left: Vec<i64> = ApiToken::query().get().await?.iter().map(|token| token.id).collect();
    assert_eq!(left, [phone.id]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_one_token_still_deletes_it_as_a_model(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let phone = ada.create_token("Phone").await?.token;
    let id = phone.id;
    let events = event::fake();

    phone.revoke().await?;

    let deleted: Vec<i64> = events
        .dispatched::<Deleted<ApiToken>>()
        .iter()
        .map(|event| event.model.id)
        .collect();
    assert_eq!(deleted, [id], "listeners of the model's deletion hear of it, as before");
    assert_eq!(revoked(&events), [("user".to_owned(), ada.id, names(&["Phone"]))]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_several_holders_at_once_tells_each_that_had_tokens(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let cyd = User::named("Cyd").await?;
    let ada_phone = ada.create_token("Phone").await?.token;
    let bob_desk = bob.create_token("Desk").await?.token;
    let events = event::fake();

    assert_eq!(revoke_tokens_of(&[ada.clone(), bob.clone(), cyd]).await?, 2);

    let told: Vec<(i64, Vec<(i64, String)>)> = events
        .dispatched::<TokensRevoked>()
        .iter()
        .map(|event| {
            let tokens = event
                .tokens
                .iter()
                .map(|token| (token.id, token.name.clone()))
                .collect();
            (event.holder_id, tokens)
        })
        .collect();
    assert_eq!(
        told,
        [
            (ada.id, vec![(ada_phone.id, "Phone".to_owned())]),
            (bob.id, vec![(bob_desk.id, "Desk".to_owned())]),
        ]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_page_and_the_commands_tell_what_they_revoke(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let phone = ada.create_token("Phone").await?.token;
    let laptop = ada.create_token("Laptop").await?.token;
    ada.create_token("Watch").await?;
    let events = event::fake();

    app.delete(format!("/settings/api-tokens/{}", phone.id))
        .header("accept", "application/json")
        .acting_as(&ada)
        .await
        .assert_successful();
    app.command(&format!("api-tokens:revoke {}", laptop.id))
        .await
        .assert_successful();
    app.command(&format!("api-tokens:revoke-all {}", ada.id))
        .await
        .assert_successful();

    assert_eq!(
        revoked(&events),
        [
            ("user".to_owned(), ada.id, names(&["Phone"])),
            ("user".to_owned(), ada.id, names(&["Laptop"])),
            ("user".to_owned(), ada.id, names(&["Watch"])),
        ]
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn pruning_expired_tokens_revokes_nothing(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    ada.create_token("Old").expires_in_days(1).await?;
    app.travel(3.days());
    let events = event::fake();

    assert_eq!(prune_expired(24).await?, 1);

    events.assert_nothing_dispatched();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn forgetting_a_holder_revokes_its_tokens_and_tells_it_is_deleted(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let robot = Robot::numbered(ada.id);
    ada.create_token("Phone").await?;
    ada.create_token("Laptop").await?;
    robot.create_token("Arm").await?;
    let events = event::fake();

    assert_eq!(ada.forget_token_holder().await?, 2);

    assert_eq!(
        revoked(&events),
        [("user".to_owned(), ada.id, names(&["Phone", "Laptop"]))]
    );
    let deleted = events.dispatched::<TokenHolderDeleted>();
    assert_eq!(deleted.len(), 1);
    assert_eq!(
        (deleted[0].holder_type.as_str(), deleted[0].holder_id),
        ("user", ada.id)
    );
    assert_eq!(
        robot.tokens().await?.len(),
        1,
        "a holder of another kind with the same key keeps its tokens"
    );

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holder_without_tokens_is_forgotten_too(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let events = event::fake();

    assert_eq!(ada.forget_token_holder().await?, 0);

    events
        .assert_not_dispatched::<TokensRevoked>()
        .assert_dispatched_times::<TokenHolderDeleted>(1);

    Ok(())
}

fn refusing_to_forget() -> Application {
    common::configure(common::provider())
        .with_events(|events, _| {
            events.listen_at_dispatch(async |_: Event<TokenHolderDeleted>| -> laravel::Result<()> {
                Err(laravel::abort_with(500, "the listener refuses"))
            });
        })
        .create()
}

#[laravel::test(app = refusing_to_forget)]
async fn a_listener_that_fails_to_forget_the_holder_keeps_its_tokens(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    ada.create_token("Phone").await?;

    assert!(undone(ada.forget_token_holder().await));

    assert_eq!(ada.tokens().await?.len(), 1);

    Ok(())
}

fn refusing() -> Application {
    common::configure(common::provider())
        .with_events(|events, _| {
            events.listen_at_dispatch(async |_: Event<TokenIssued>| -> laravel::Result<()> {
                Err(laravel::abort_with(500, "the listener refuses"))
            });
            events.listen_at_dispatch(async |_: Event<TokensRevoked>| -> laravel::Result<()> {
                Err(laravel::abort_with(500, "the listener refuses"))
            });
        })
        .create()
}

#[laravel::test(app = refusing)]
async fn a_listener_in_the_transaction_that_fails_undoes_the_change(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    assert!(undone(ada.create_token("Phone").await));
    assert_eq!(ApiToken::query().count().await?, 0);

    let kept = {
        let _quiet = event::fake();
        ada.create_token("Laptop").await?.token
    };
    assert!(undone(kept.clone().revoke().await));
    assert!(undone(ada.revoke_tokens().await));
    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}
