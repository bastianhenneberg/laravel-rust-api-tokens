//! The routes with which a signed-in user looks after their tokens, as a client that asks for JSON uses them, with
//! or without the `ui` feature, the `management` switch in front of them, and a guest's browser; and the limit on
//! issuing tokens, which holds wherever a request issues one, also on the application's own routes, and what a browser
//! form and a JSON client get beyond it.

mod common;

use common::{ADMINISTER, PASSWORD, READ_POSTS, User, token_for};
use laravel::testing::prelude::*;
use laravel::{event, feature};
use laravel_rust_api_tokens::events::IssuingLimitReached;
use laravel_rust_api_tokens::{ABILITY_NOT_GRANTABLE, ApiToken, HasApiTokens, management};
use serde_json::json;

const JSON: (&str, &str) = ("accept", "application/json");

const INERTIA: [(&str, &str); 3] = [
    ("x-inertia", "true"),
    ("x-requested-with", "XMLHttpRequest"),
    ("accept", "text/html, application/xhtml+xml"),
];

#[laravel::test(app = common::create)]
async fn a_guest_gets_no_tokens_and_makes_none(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = ada.create_token("phone").await?.token;

    app.get("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .await
        .assert_unauthorized();
    app.post("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .json(json!({ "name": "phone", "current_password": PASSWORD }))
        .await
        .assert_unauthorized();
    app.delete(format!("/settings/api-tokens/{}", token.id))
        .header(JSON.0, JSON.1)
        .await
        .assert_unauthorized();
    app.delete("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .await
        .assert_unauthorized();
    app.assert_model_exists(&token).await;
    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_guests_browser_is_sent_to_the_login_page(app: Application) -> laravel::Result<()> {
    app.get("/settings/api-tokens").await.assert_redirect_to("/login");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_list_holds_only_the_users_own_tokens_without_their_secrets(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    ada.create_token("first").await?;
    ada.create_token("second").abilities([READ_POSTS]).await?;
    User::named("Bob").await?.create_token("bob's").await?;

    let response = app
        .get("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await;

    response
        .assert_ok()
        .assert_json(json!([
            { "name": "second", "abilities": ["posts:read"], "last_used_at": null },
            { "name": "first", "abilities": [] },
        ]))
        .assert_json_count(2);
    assert!(!response.text().contains("secret_hash"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_is_issued_once_the_password_confirms_it(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;

    let response = app
        .post("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .json(json!({
            "name": "Deployment",
            "abilities": ["posts:read"],
            "expires_in_days": 30,
            "current_password": PASSWORD,
        }))
        .await;

    response
        .assert_created()
        .assert_header("cache-control", "no-store")
        .assert_json(json!({ "token": { "name": "Deployment", "abilities": ["posts:read"] } }));
    let plain = response.json()["plain_text_token"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let stored = ApiToken::query().first_or_fail().await?;
    assert_eq!(stored.holder_id, ada.id);
    assert_eq!(stored.expires_at, laravel::now().plus(30.days()).timestamp());
    assert!(plain.starts_with(&format!("test_{}_", stored.id)));
    app.get("/api/posts").token(&plain).await.assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_wrong_password_or_invalid_input_issues_nothing(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let post = async |body: serde_json::Value| {
        app.post("/settings/api-tokens")
            .header(JSON.0, JSON.1)
            .acting_as(&ada)
            .json(body)
            .await
    };

    post(json!({ "name": "phone", "current_password": "wrong" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["current_password"]);
    post(json!({ "current_password": PASSWORD }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);
    post(json!({ "name": "phone", "current_password": PASSWORD, "abilities": ["posts:read", "posts:read"] }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["abilities"]);
    post(json!({ "name": "phone", "current_password": PASSWORD, "abilities": [ADMINISTER.name()] }))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.abilities.0", ABILITY_NOT_GRANTABLE);
    post(json!({ "name": "phone", "current_password": PASSWORD, "expires_in_days": 1000 }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["expires_in_days"]);
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn issuing_and_password_guesses_are_throttled(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    for _ in 0..6 {
        app.post("/settings/api-tokens")
            .header(JSON.0, JSON.1)
            .acting_as(&ada)
            .json(json!({ "name": "phone", "current_password": "guess" }))
            .await
            .assert_unprocessable();
    }

    app.post("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .json(json!({ "name": "phone", "current_password": PASSWORD }))
        .await
        .assert_too_many_requests();
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_account_tries_issuing_twenty_times_at_once_then_one_every_three_minutes_from_any_address(
    app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let events = event::fake();
    let guess = async |address: u8| {
        app.post("/settings/api-tokens")
            .header(JSON.0, JSON.1)
            .acting_as(&ada)
            .with_ip([203, 0, 113, address])
            .json(json!({ "name": "phone", "current_password": "guess" }))
            .await
            .status()
            .as_u16()
    };

    // Six a minute from ever new addresses; the hour gives one try back every three minutes, so the 21st is the last.
    let mut tries = 0_u8;
    while tries < 18 {
        assert_eq!(guess(tries).await, 422);
        tries += 1;
        if tries.is_multiple_of(6) {
            app.travel(61.seconds());
        }
    }
    assert_eq!((guess(18).await, guess(19).await), (422, 422));
    assert!(events.dispatched::<IssuingLimitReached>().is_empty());
    assert_eq!(guess(20).await, 422);

    app.post("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .with_ip([198, 51, 100, 1])
        .json(json!({ "name": "phone", "current_password": PASSWORD }))
        .await
        .assert_too_many_requests();
    let told = events.dispatched::<IssuingLimitReached>();
    assert_eq!(told.len(), 1);
    assert_eq!((told[0].holder_type.as_str(), told[0].holder_id), ("user", ada.id));
    assert_eq!(ApiToken::query().count().await?, 0);

    let bob = User::named("Bob").await?;
    app.post("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&bob)
        .json(json!({ "name": "phone", "current_password": PASSWORD }))
        .await
        .assert_created();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_user_revokes_one_of_their_tokens_but_not_anothers(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let adas = ada.create_token("phone").await?.token;
    let bobs = bob.create_token("phone").await?.token;

    app.delete(format!("/settings/api-tokens/{}", bobs.id))
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_not_found();
    app.delete("/settings/api-tokens/999999")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_not_found();
    app.assert_model_exists(&bobs).await;

    app.delete(format!("/settings/api-tokens/{}", adas.id))
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_no_content();
    app.assert_model_missing(&adas).await;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_user_revokes_all_their_tokens_at_once(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    ada.create_token("phone").await?;
    ada.create_token("laptop").await?;
    bob.create_token("phone").await?;

    app.delete("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_no_content();

    assert!(ada.tokens().await?.is_empty());
    assert_eq!(bob.tokens().await?.len(), 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn switched_off_the_routes_are_missing_and_no_token_signs_anyone_in(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issued = ada.create_token("phone").await?;
    let other = token_for(&ada, &[READ_POSTS]).await?;
    feature::deactivate(management).await?;

    app.get("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_not_found();
    app.delete(format!("/settings/api-tokens/{}", issued.token.id))
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_not_found();
    assert_eq!(laravel_rust_api_tokens::menu().await?, Vec::new());
    // The check still runs and turns every token away, and notes none as used: a switch never lets a request through.
    app.get("/api/me")
        .token(issued.plain_text_token.expose())
        .await
        .assert_unauthorized();
    app.get("/api/posts").token(&other).await.assert_unauthorized();
    app.assert_model_exists(&issued.token).await;
    let used = ApiToken::query()
        .filter(ApiToken::last_used_at.is_not_null())
        .count()
        .await?;
    assert_eq!(used, 0);

    feature::activate(management).await?;
    app.get("/settings/api-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_ok();
    app.get("/api/me")
        .token(issued.plain_text_token.expose())
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_menu_names_the_token_page_where_it_is_mounted(_app: Application) -> laravel::Result<()> {
    let [tokens] = laravel_rust_api_tokens::menu().await?.try_into().expect("one page");

    assert_eq!(tokens.label, "api-tokens.title");
    assert!(tokens.href.ends_with("/settings/api-tokens"), "{}", tokens.href);
    assert_eq!(tokens.flag, "api_tokens");

    Ok(())
}

// The hour gives a try back every three minutes: whoever uses each one up reaches the ceiling again and again, and is
// told once an hour all the same.
#[laravel::test(app = common::create)]
async fn a_holder_at_the_ceiling_is_told_once_an_hour(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let events = event::fake();
    let mut statuses = Vec::new();

    for _ in 0..120 {
        let answer = app
            .post("/settings/api-tokens")
            .header(JSON.0, JSON.1)
            .acting_as(&ada)
            .json(json!({ "name": "phone", "current_password": "guess" }))
            .await;
        statuses.push(answer.status().as_u16());
        app.travel(61.seconds());
        if statuses.len() == 60 {
            assert_eq!(events.dispatched::<IssuingLimitReached>().len(), 1);
        }
    }

    assert!(statuses.contains(&429));
    assert_eq!(events.dispatched::<IssuingLimitReached>().len(), 2);

    Ok(())
}

// Each account is told of its own ceiling: one that reached it doesn't silence another.
#[laravel::test(app = common::create)]
async fn each_account_at_the_ceiling_is_told_of_its_own(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let events = event::fake();
    let guess = async |user: &User| {
        app.post("/settings/api-tokens")
            .header(JSON.0, JSON.1)
            .acting_as(user)
            .json(json!({ "name": "phone", "current_password": "guess" }))
            .await;
    };

    for _ in 0..60 {
        guess(&ada).await;
        guess(&bob).await;
        app.travel(61.seconds());
    }

    let told: Vec<i64> = events
        .dispatched::<IssuingLimitReached>()
        .iter()
        .map(|reached| reached.holder_id)
        .collect();
    assert_eq!(told.len(), 2);
    assert!(told.contains(&ada.id) && told.contains(&bob.id));

    Ok(())
}

/// Room for more tokens than the limits let through, so the limits are what stops them.
fn many_tokens() -> Application {
    common::configure(common::provider().max_tokens_per_holder(100)).create()
}

#[laravel::test(app = many_tokens)]
async fn a_route_of_the_application_issues_within_the_same_limits(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let events = event::fake();
    let issue = async || {
        app.post("/own-tokens")
            .header(JSON.0, JSON.1)
            .acting_as(&ada)
            .await
            .status()
            .as_u16()
    };

    for _ in 0..6 {
        assert_eq!(issue().await, 200);
    }
    assert_eq!(issue().await, 429, "six a minute");

    let mut issued = 6;
    while issued < 20 {
        app.travel(61.seconds());
        for _ in 0..(20 - issued).min(6) {
            assert_eq!(issue().await, 200);
            issued += 1;
        }
    }
    assert!(events.dispatched::<IssuingLimitReached>().is_empty());
    // The hour gives one try back every three minutes: the 21st is the last.
    assert_eq!(issue().await, 200);
    assert_eq!(events.dispatched::<IssuingLimitReached>().len(), 1);
    assert_eq!(issue().await, 429, "twenty at once over the hour");
    assert_eq!(ApiToken::query().count().await?, 21);

    Ok(())
}

#[laravel::test(app = many_tokens)]
async fn the_packages_route_counts_each_try_once(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let issue = async || {
        app.post("/settings/api-tokens")
            .header(JSON.0, JSON.1)
            .acting_as(&ada)
            .json(json!({ "name": "phone", "current_password": PASSWORD }))
            .await
            .status()
            .as_u16()
    };

    for _ in 0..6 {
        assert_eq!(issue().await, 201);
    }
    assert_eq!(issue().await, 429);
    assert_eq!(ApiToken::query().count().await?, 6);

    Ok(())
}

#[laravel::test(app = many_tokens)]
async fn a_route_with_the_limit_counts_password_guesses_before_checking_them(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let confirm = async |password: &str| {
        app.post("/own-tokens/confirmed")
            .header(JSON.0, JSON.1)
            .acting_as(&ada)
            .json(json!({ "name": "phone", "current_password": password }))
            .await
            .status()
            .as_u16()
    };

    assert_eq!(
        confirm(PASSWORD).await,
        200,
        "the route counts the try, issuing doesn't count it again"
    );
    for _ in 0..5 {
        assert_eq!(confirm("guess").await, 422);
    }
    assert_eq!(confirm(PASSWORD).await, 429);
    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = many_tokens)]
async fn a_token_for_a_resource_leaves_the_limit_to_its_issuer(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    for _ in 0..7 {
        app.post("/own-tokens/resource")
            .header(JSON.0, JSON.1)
            .acting_as(&ada)
            .await
            .assert_ok();
    }
    assert_eq!(ApiToken::query().count().await?, 7);

    Ok(())
}

#[laravel::test(app = many_tokens)]
async fn issuing_outside_a_request_counts_nothing(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    for _ in 0..25 {
        ada.create_token("seeded").await?;
    }

    assert_eq!(ApiToken::query().count().await?, 25);

    Ok(())
}

/// Uses up the minute of `user`'s tries on the package's route, with wrong passwords.
async fn use_up_the_minute(app: &Application, user: &User) {
    for _ in 0..6 {
        app.post("/settings/api-tokens")
            .header(JSON.0, JSON.1)
            .acting_as(user)
            .json(json!({ "name": "phone", "current_password": "guess" }))
            .await
            .assert_unprocessable();
    }
}

#[laravel::test(app = common::create)]
async fn a_form_beyond_the_limit_goes_back_with_the_wait_under_the_name(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    use_up_the_minute(&app, &ada).await;

    let mut form = app
        .post("/settings/api-tokens")
        .acting_as(&ada)
        .from("/settings/api-tokens");
    for (name, value) in INERTIA {
        form = form.header(name, value);
    }
    form.form([("name", "phone"), ("current_password", PASSWORD)])
        .await
        .assert_redirect_back_with_errors(&["name"])
        .assert_header_missing("retry-after")
        .assert_invalid_messages(&[(
            "name",
            "Too many tries to issue a token. Please try again in 10 seconds.",
        )]);
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_form_of_the_application_shows_the_wait_in_the_users_language(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    use_up_the_minute(&app, &ada).await;

    for (language, message) in [
        ("en", "Too many tries to issue a token. Please try again in 10 seconds."),
        (
            "de",
            "Zu viele Versuche, ein Token auszustellen. Bitte versuche es in 10 Sekunden erneut.",
        ),
    ] {
        let mut form = app.post("/own-tokens").acting_as(&ada).from("/profile");
        for (name, value) in INERTIA {
            form = form.header(name, value);
        }
        form.header("accept-language", language)
            .await
            .assert_redirect_back_with_errors(&["name"])
            .assert_invalid_messages(&[("name", message)]);
    }
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_last_second_is_said_in_the_singular(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    use_up_the_minute(&app, &ada).await;
    app.travel(9.seconds());

    for (language, message) in [
        ("en", "Too many tries to issue a token. Please try again in 1 second."),
        (
            "de",
            "Zu viele Versuche, ein Token auszustellen. Bitte versuche es in 1 Sekunde erneut.",
        ),
    ] {
        app.post("/own-tokens")
            .acting_as(&ada)
            .from("/profile")
            .header("accept-language", language)
            .await
            .assert_invalid_messages(&[("name", message)]);
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_json_client_beyond_the_limit_gets_429_with_the_wait(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    use_up_the_minute(&app, &ada).await;

    for (route, language, message) in [
        (
            "/settings/api-tokens",
            "en",
            "Too many tries to issue a token. Please try again in 10 seconds.",
        ),
        (
            "/own-tokens",
            "de",
            "Zu viele Versuche, ein Token auszustellen. Bitte versuche es in 10 Sekunden erneut.",
        ),
    ] {
        app.post(route)
            .header(JSON.0, JSON.1)
            .header("accept-language", language)
            .acting_as(&ada)
            .json(json!({ "name": "phone", "current_password": PASSWORD }))
            .await
            .assert_too_many_requests()
            .assert_header("retry-after", "10")
            .assert_json_path("message", message)
            .assert_json_path("errors.name", [message]);
    }
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_mark_set_by_the_application_doesnt_stop_the_counting(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    use_up_the_minute(&app, &ada).await;

    app.post("/own-tokens/marked")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_too_many_requests();
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_try_beyond_the_hour_says_how_long_to_wait_as_well(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    for minute in 0..4 {
        let tries = if minute < 3 { 6 } else { 3 };
        for _ in 0..tries {
            app.post("/settings/api-tokens")
                .header(JSON.0, JSON.1)
                .acting_as(&ada)
                .json(json!({ "name": "phone", "current_password": "guess" }))
                .await
                .assert_unprocessable();
        }
        app.travel(61.seconds());
    }
    // Twenty at once and one back after three minutes: the 22nd try waits for the sixth minute, 116 seconds away.
    let message = "Too many tries to issue a token. Please try again in 116 seconds.";

    app.post("/own-tokens")
        .header(JSON.0, JSON.1)
        .acting_as(&ada)
        .await
        .assert_too_many_requests()
        .assert_header("retry-after", "116")
        .assert_json_path("errors.name", [message]);
    let mut form = app.post("/own-tokens").acting_as(&ada).from("/profile");
    for (name, value) in INERTIA {
        form = form.header(name, value);
    }
    form.await
        .assert_redirect_back_with_errors(&["name"])
        .assert_invalid_messages(&[("name", message)]);

    Ok(())
}
