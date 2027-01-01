#[path = "common/checksum.rs"]
mod checksum;
mod common;
#[path = "common/robot.rs"]
mod robot;

use checksum::checksummed;
use common::{READ_POSTS, User, token_for};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::queue::{Queueable, job};
use laravel_rust_api_tokens::{
    ApiToken, HasApiTokens, Rejection, TOKEN_IN_URL, UNAUTHENTICATED, authenticate, current_token,
};
use robot::Robot;
use serde_json::json;

/// The application of a project moving its tokens over: tokens without a checksum work, too.
fn moving_over() -> Application {
    common::configure(common::provider().accept_tokens_without_checksum()).create()
}

/// Everything a rejected token gets, whatever is wrong with it: nothing tells one reason from another.
fn assert_invalid_token(response: &TestResponse) {
    response
        .assert_unauthorized()
        .assert_header("www-authenticate", r#"Bearer error="invalid_token""#)
        .assert_json(json!({ "message": UNAUTHENTICATED }));
}

/// A token of the right shape and checksum whose id and secret are guessed, so it is looked up and fails.
fn guess() -> String {
    checksummed("test", "999999", &"A".repeat(40))
}

async fn invalid(app: &Application, token: &str) -> TestResponse {
    app.get("/api/me").token(token).await
}

#[laravel::test(app = common::create)]
async fn a_request_without_a_token_is_asked_for_one(app: Application) -> laravel::Result<()> {
    app.get("/api/me")
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Bearer")
        .assert_json(json!({ "message": UNAUTHENTICATED }));

    // Also a browser, which an API sends no login page.
    app.get("/api/me")
        .header("accept", "text/html")
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Bearer");

    // And on a route of neither group, which the framework would answer with a redirect there.
    app.get("/feed")
        .header("accept", "text/html")
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Bearer")
        .assert_see(UNAUTHENTICATED);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_route_that_takes_the_session_too_lets_a_signed_in_user_in_without_a_token(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let bobs = token_for(&bob, &[]).await?;
    let signed_in = app.post(format!("/sign-in/{}", ada.id)).await;

    app.get("/me")
        .with_cookies_from(&signed_in)
        .await
        .assert_ok()
        .assert_json(json!({ "id": ada.id, "name": "Ada" }));
    // A token comes before the session.
    app.get("/me")
        .with_cookies_from(&signed_in)
        .token(&bobs)
        .await
        .assert_ok()
        .assert_json(json!({ "id": bob.id, "name": "Bob" }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_refused_token_never_falls_back_to_the_session(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let signed_in = app.post(format!("/sign-in/{}", ada.id)).await;

    for wrong in ["nonsense".to_owned(), guess()] {
        assert_invalid_token(
            &app.get("/me")
                .header("accept", "application/json")
                .with_cookies_from(&signed_in)
                .token(&wrong)
                .await,
        );
    }
    app.get("/me?access_token=nonsense")
        .with_cookies_from(&signed_in)
        .await
        .assert_status(StatusCode::BAD_REQUEST);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_guest_of_a_route_that_takes_the_session_too_is_sent_to_the_login_page(
    app: Application,
) -> laravel::Result<()> {
    app.get("/me")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");
    app.get("/me")
        .header("accept", "application/json")
        .await
        .assert_unauthorized()
        .assert_json(json!({ "message": UNAUTHENTICATED }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_optional_token_may_be_missing_but_not_wrong(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;

    app.get("/api/greeting").await.assert_ok().assert_see("Hello, guest");
    app.get("/api/greeting")
        .token(&token)
        .await
        .assert_ok()
        .assert_see("Hello, Ada");
    assert_invalid_token(&app.get("/api/greeting").token(guess()).await);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_working_token_acts_as_its_holder(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;

    app.get("/api/me")
        .token(&token)
        .await
        .assert_ok()
        .assert_json(json!({ "id": ada.id, "name": "Ada" }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_of_the_wrong_shape_is_rejected(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;

    for wrong in [
        "nonsense".to_owned(),
        format!("{token}x"),
        token[..token.len() - 1].to_owned(),
        token.replacen("test_", "TEST_", 1),
    ] {
        assert_invalid_token(&invalid(&app, &wrong).await);
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_with_a_wrong_checksum_is_rejected(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    let mut changed = token.clone().into_bytes();
    let last = changed.len() - 1;
    changed[last] = if changed[last] == b'a' { b'b' } else { b'a' };

    assert_invalid_token(&invalid(&app, &String::from_utf8_lossy(&changed)).await);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_with_a_wrong_secret_or_an_unknown_id_is_rejected(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issued = ada.create_token("phone").await?;
    let other = ada.create_token("laptop").await?;
    let id = issued.token.id.to_string();
    // Another token's secret behind this token's id, with a checksum that fits: only the stored hash tells.
    let wrong_secret = checksummed("test", &id, secret_of(other.plain_text_token.expose()));
    let unknown_id = checksummed("test", "999999", secret_of(issued.plain_text_token.expose()));

    assert_invalid_token(&invalid(&app, &wrong_secret).await);
    assert_invalid_token(&invalid(&app, &unknown_id).await);
    app.get("/api/me")
        .token(checksummed("test", &id, secret_of(issued.plain_text_token.expose())))
        .await
        .assert_ok();

    Ok(())
}

/// The 40 letters and digits between a token's id and its checksum.
fn secret_of(token: &str) -> &str {
    &token[token.len() - 46..token.len() - 6]
}

#[laravel::test(app = common::create)]
async fn an_expired_token_is_rejected(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada
        .create_token("phone")
        .expires_in_days(1)
        .await?
        .plain_text_token
        .expose()
        .to_owned();

    app.get("/api/me").token(&token).await.assert_ok();
    app.travel(25.hours());

    assert_invalid_token(&invalid(&app, &token).await);

    Ok(())
}

// A token works until its `expires_at` and no longer at that moment, as with a JWT's `exp` (RFC 7519 §4.1.4).
#[laravel::test(app = common::create)]
async fn a_token_stops_working_at_the_moment_it_expires(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    let issued = ada.create_token("phone").expires_in_days(1).await?;
    let token = issued.plain_text_token.expose();

    app.travel(23.hours().minutes(59).seconds(59));
    app.get("/api/me").token(token).await.assert_ok();
    assert!(!ApiToken::query().find_or_fail(issued.token.id).await?.is_expired());

    app.travel(1.seconds());
    assert_invalid_token(&invalid(&app, token).await);
    assert!(ApiToken::query().find_or_fail(issued.token.id).await?.is_expired());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_revoked_token_is_rejected(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issued = ada.create_token("phone").await?;
    issued.token.revoke().await?;

    assert_invalid_token(&invalid(&app, issued.plain_text_token.expose()).await);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_whose_holder_is_gone_or_barred_is_rejected(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let adas = token_for(&ada, &[]).await?;
    let bobs = token_for(&bob, &[]).await?;

    ada.delete().await?;
    let mut bob = bob;
    update!(bob { is_active: false }).await?;

    assert_invalid_token(&invalid(&app, &adas).await);
    assert_invalid_token(&invalid(&app, &bobs).await);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_rests_while_its_holder_is_barred_and_is_gone_only_once_revoked(
    app: Application,
) -> laravel::Result<()> {
    let mut bob = User::named("Bob").await?;
    let token = token_for(&bob, &[]).await?;

    update!(bob { is_active: false }).await?;
    assert_invalid_token(&invalid(&app, &token).await);
    update!(bob { is_active: true }).await?;
    app.get("/api/me").token(&token).await.assert_ok();

    update!(bob { is_active: false }).await?;
    bob.revoke_tokens().await?;
    update!(bob { is_active: true }).await?;
    assert_invalid_token(&invalid(&app, &token).await);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_issued_before_its_holders_credentials_changed_is_rejected(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    let before = token_for(&ada, &[]).await?;
    app.get("/api/me").token(&before).await.assert_ok();

    update!(ada {
        credentials_changed_at: Some(laravel::now().timestamp())
    })
    .await?;
    let after = token_for(&ada, &[]).await?;

    assert_invalid_token(&invalid(&app, &before).await);
    app.get("/api/me").token(&after).await.assert_ok();

    Ok(())
}

// The column keeps microseconds, the clock nanoseconds: a token issued in the same moment as the change, such as in
// the request that changed the password, must still work.
#[laravel::test(app = common::create)]
async fn a_token_issued_at_the_moment_the_credentials_changed_works(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    let issued = ada.create_token("phone").await?;
    let stored = ApiToken::query()
        .find(issued.token.id)
        .await?
        .map(|token| token.created_at);

    update!(ada {
        credentials_changed_at: stored
    })
    .await?;

    app.get("/api/me")
        .token(issued.plain_text_token.expose())
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_of_another_kind_of_holder_with_the_same_id_is_rejected(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let robots = Robot::numbered(ada.id)
        .create_token("robot")
        .await?
        .plain_text_token
        .expose()
        .to_owned();

    assert_invalid_token(&invalid(&app, &robots).await);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_in_the_url_is_refused_even_with_a_header(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;

    for url in [
        format!("/api/me?access_token={token}"),
        format!("/api/me?page=1&access%5Ftoken={token}"),
        format!("/api/me?access%5ftoken={token}"),
        format!("/api/me?%61ccess_token={token}"),
        "/api/me?access_token".to_owned(),
        format!("/api/me?token={token}"),
        format!("/api/me?%74oken={token}"),
    ] {
        app.get(&url)
            .token(&token)
            .await
            .assert_bad_request()
            .assert_header("www-authenticate", r#"Bearer error="invalid_request""#)
            .assert_json(json!({ "message": TOKEN_IN_URL }));
    }
    app.get("/api/me?my_access_token=1").token(&token).await.assert_ok();
    app.get("/api/me?token=invitation-42").token(&token).await.assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_of_an_earlier_prefix_still_works(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    let id = token.split('_').nth(1).unwrap_or_default();
    // The same secret, issued under another prefix: only its checksum differs.
    let earlier = checksummed("old", id, secret_of(&token));

    app.get("/api/me").token(&earlier).await.assert_ok();

    Ok(())
}

/// A token for `user` as an application moving over stores the tokens it issued without a checksum: marked so.
async fn moved_over_token_for(user: &User) -> laravel::Result<String> {
    let issued = user.create_token("moved over").await?;
    let id = issued.token.id;
    laravel::db::query!("UPDATE api_tokens SET issued_without_checksum = true WHERE id = {id}")
        .update()
        .await?;

    Ok(issued.plain_text_token.expose().to_owned())
}

/// The token without its six checksum characters.
fn cut_short(token: &str) -> &str {
    &token[..token.len() - 6]
}

#[laravel::test(app = common::create)]
async fn a_token_without_checksum_is_refused_by_default(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    let moved = moved_over_token_for(&ada).await?;

    assert_invalid_token(&invalid(&app, cut_short(&token)).await);
    assert_invalid_token(&invalid(&app, cut_short(&moved)).await);
    app.get("/api/me").token(&moved).await.assert_ok();

    Ok(())
}

#[laravel::test(app = moving_over)]
async fn a_token_issued_without_checksum_works_without_one_when_the_application_lets_it_in(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let moved = moved_over_token_for(&ada).await?;
    let without = cut_short(&moved);

    app.get("/api/me").token(without).await.assert_ok();
    app.get("/api/me").token(&moved).await.assert_ok();
    let last = if without.ends_with('a') { "b" } else { "a" };
    assert_invalid_token(&invalid(&app, &format!("{}{last}", &without[..without.len() - 1])).await);

    Ok(())
}

#[laravel::test(app = moving_over)]
async fn a_token_issued_with_a_checksum_is_refused_without_it_and_counts_as_a_failure(
    app: Application,
) -> laravel::Result<()> {
    // The budget refills as time goes by: a slow run would get a try back before the last one.
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;

    for _ in 0..30 {
        assert_invalid_token(
            &app.get("/api/me")
                .token(cut_short(&token))
                .with_ip([203, 0, 113, 15])
                .await,
        );
    }
    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 15])
        .await
        .assert_too_many_requests();
    app.get("/api/me").token(&token).await.assert_ok();

    Ok(())
}

/// One IPv6 client: a provider hands it a whole /64, so the addresses in it count together.
#[laravel::test(app = common::create)]
async fn an_ipv6_client_counts_by_its_64(app: Application) -> laravel::Result<()> {
    // The budget refills as time goes by: a slow run would get a try back before the last one.
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    for host in 0..30 {
        let address = [0x2001, 0xdb8, 0, 1, 0, 0, 0, host];
        assert_invalid_token(&app.get("/api/me").token(guess()).with_ip(address).await);
    }

    app.get("/api/me")
        .token(&token)
        .with_ip([0x2001, 0xdb8, 0, 1, 0xffff, 0, 0, 1])
        .await
        .assert_too_many_requests();
    app.get("/api/me")
        .token(&token)
        .with_ip([0x2001, 0xdb8, 0, 2, 0, 0, 0, 1])
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn guessing_stops_after_thirty_failures_from_one_address(app: Application) -> laravel::Result<()> {
    // The budget refills as time goes by: a slow run would get a try back before the last one.
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    for _ in 0..30 {
        assert_invalid_token(&app.get("/api/me").token(guess()).with_ip([203, 0, 113, 5]).await);
    }

    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 5])
        .await
        .assert_too_many_requests()
        .assert_header("retry-after", "2");
    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 6])
        .await
        .assert_ok();

    // One attempt comes back every two seconds.
    app.travel(1.seconds());
    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 5])
        .await
        .assert_too_many_requests();
    app.travel(1.seconds());
    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 5])
        .await
        .assert_ok();
    assert_invalid_token(&app.get("/api/me").token(guess()).with_ip([203, 0, 113, 5]).await);
    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 5])
        .await
        .assert_too_many_requests();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn broken_tokens_dont_count_against_the_address(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    let last = if token.ends_with('x') { "y" } else { "x" };
    let wrong_checksum = format!("{}{last}", &token[..token.len() - 1]);

    for broken in ["test_1_wrong", "nonsense", wrong_checksum.as_str()] {
        for _ in 0..30 {
            assert_invalid_token(&app.get("/api/me").token(broken).with_ip([203, 0, 113, 13]).await);
        }
    }

    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 13])
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_limit_counts_in_the_applications_cache(app: Application) -> laravel::Result<()> {
    // The budget refills as time goes by: a slow run would get a try back before the last one.
    app.freeze_time();
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    for _ in 0..30 {
        assert_invalid_token(&app.get("/api/me").token(guess()).with_ip([203, 0, 113, 8]).await);
    }
    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 8])
        .await
        .assert_too_many_requests();

    laravel::cache::flush().await?;

    app.get("/api/me")
        .token(&token)
        .with_ip([203, 0, 113, 8])
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_working_token_doesnt_count_against_the_limit(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;
    for _ in 0..40 {
        app.get("/api/me").token(&token).await.assert_ok();
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn use_is_noted_at_most_once_a_minute(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    let issued = ada.create_token("phone").await?;
    let first_use = laravel::now().timestamp();

    app.get("/api/me")
        .token(issued.plain_text_token.expose())
        .await
        .assert_ok();
    app.travel(30.seconds());
    app.get("/api/me")
        .token(issued.plain_text_token.expose())
        .await
        .assert_ok();
    let noted = ApiToken::query().find_or_fail(issued.token.id).await?.last_used_at;
    assert_eq!(noted, Some(first_use));

    app.travel(31.seconds());
    app.get("/api/me")
        .token(issued.plain_text_token.expose())
        .await
        .assert_ok();
    let noted = ApiToken::query().find_or_fail(issued.token.id).await?.last_used_at;
    assert_eq!(noted, Some(laravel::now().timestamp()));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_current_token_is_the_one_the_request_came_with(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issued = ada.create_token("phone").abilities([READ_POSTS]).await?;
    ada.create_token("laptop").await?;

    app.get("/api/token")
        .token(issued.plain_text_token.expose())
        .await
        .assert_ok()
        .assert_json(json!({ "id": issued.token.id, "name": "phone", "abilities": ["posts:read"] }));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_secret_hash_never_leaves_the_server(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;

    let response = app.get("/api/token").token(&token).await;

    response.assert_ok();
    assert!(response.json().get("secret_hash").is_none());
    // Nor does a log line that prints the token.
    let stored = ApiToken::query()
        .find_or_fail(response.json()["id"].as_i64().unwrap_or_default())
        .await?;
    assert!(format!("{stored:?}").contains("secret_hash: SecretHash([removed])"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn logging_out_revokes_only_the_current_token(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let phone = token_for(&ada, &[]).await?;
    let laptop = token_for(&ada, &[]).await?;

    app.delete("/api/logout").token(&phone).await.assert_no_content();

    assert_invalid_token(&invalid(&app, &phone).await);
    app.get("/api/me").token(&laptop).await.assert_ok();
    assert_eq!(ada.tokens().await?.len(), 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn acting_as_a_user_skips_the_guard_but_carries_no_token(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    app.get("/api/me").acting_as(&ada).await.assert_ok();
    app.get("/api/token")
        .acting_as(&ada)
        .await
        .assert_unauthorized()
        .assert_header("www-authenticate", "Bearer");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_new_password_revokes_every_token_through_the_applications_listener(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let adas = token_for(&ada, &[]).await?;
    token_for(&bob, &[]).await?;

    app.put("/password")
        .acting_as(&ada)
        .json(json!({ "password": "new secret" }))
        .await
        .assert_ok();

    assert_invalid_token(&invalid(&app, &adas).await);
    assert!(ada.tokens().await?.is_empty());
    assert_eq!(bob.tokens().await?.len(), 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_request_with_two_authorization_headers_is_refused(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[]).await?;

    // A proxy in front may read the other one: neither order lets the request in.
    for [first, second] in [[token.as_str(), "test_1_wrong"], ["test_1_wrong", token.as_str()]] {
        let request = laravel::axum::http::Request::get("/api/me")
            .header("authorization", format!("Bearer {first}"))
            .header("authorization", format!("Bearer {second}"))
            .body(laravel::axum::body::Body::empty())
            .map_err(|error| laravel::abort_with(500, error.to_string()))?;
        let rejection = authenticate::<User>(&Request::from_http(request)).await?.err();

        assert_eq!(rejection, Some(Rejection::SeveralHeaders));
    }

    Ok(())
}

/// Whether a job saw a token the request that dispatched it was let in with.
static JOB_SAW_TOKEN: AtomicBool = AtomicBool::new(true);

#[derive(Queueable)]
struct LooksForToken;

#[job]
impl LooksForToken {
    async fn handle(self) -> laravel::Result<()> {
        JOB_SAW_TOKEN.store(current_token().await.is_some(), Ordering::SeqCst);
        Ok(())
    }
}

#[laravel::test(app = common::create)]
async fn the_token_belongs_to_its_request_alone_not_to_the_jobs_it_dispatches(
    _app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[READ_POSTS]).await?;
    let request = laravel::axum::http::Request::get("/api/me")
        .header("authorization", format!("Bearer {token}"))
        .body(laravel::axum::body::Body::empty())
        .map_err(|error| laravel::abort_with(500, error.to_string()))?;
    let id = authenticate::<User>(&Request::from_http(request))
        .await?
        .map_err(Rejection::into_error)?
        .token
        .id;

    assert_eq!(current_token().await.map(|token| token.id), Some(id));
    assert_eq!(laravel::context::get::<i64>("api_token_id"), Some(id));
    LooksForToken.dispatch_sync().await?;
    assert!(!JOB_SAW_TOKEN.load(Ordering::SeqCst));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_id_written_into_the_context_lets_nothing_in(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issued = ada.create_token("iPhone").await?;

    laravel::context::add("api_token_id", issued.token.id);

    assert!(current_token().await.is_none());

    Ok(())
}
