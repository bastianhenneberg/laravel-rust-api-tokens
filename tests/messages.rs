//! The package's messages and the German translation it brings.

mod common;

use std::collections::BTreeSet;

use common::{READ_POSTS, User, token_for};
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{MISSING_ABILITY, UNAUTHENTICATED};
use serde_json::{Map, Value};

/// A new message without a translation fails here, and so does the translation of one that is gone.
#[laravel::test]
fn every_message_is_translated_into_german() {
    let messages: BTreeSet<&str> = include_str!("../src/messages.rs")
        .split("pub const ")
        .skip(1)
        .filter(|message| !message.starts_with("ISSUING_THROTTLED_ONE_SECOND:"))
        .map(|message| message.split('"').nth(1).expect("a message is one string"))
        .collect();
    let german: Map<String, Value> = serde_json::from_str(include_str!("../lang/de.json")).expect("valid JSON");

    assert!(messages.contains(UNAUTHENTICATED), "the messages were found");
    assert_eq!(german.keys().map(String::as_str).collect::<BTreeSet<_>>(), messages);
}

#[laravel::test(app = common::create)]
async fn a_client_is_refused_in_its_language(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let token = token_for(&ada, &[READ_POSTS]).await?;

    for (language, unauthenticated, missing_ability) in [
        ("en", UNAUTHENTICATED, MISSING_ABILITY),
        ("de", "Nicht angemeldet.", "Das Token darf das nicht."),
    ] {
        app.get("/api/me")
            .header("accept", "application/json")
            .header("accept-language", language)
            .token("not one of ours")
            .await
            .assert_unauthorized()
            .assert_json_path("message", unauthenticated);
        app.get("/api/admin")
            .header("accept", "application/json")
            .header("accept-language", language)
            .token(&token)
            .await
            .assert_forbidden()
            .assert_json_path("message", missing_ability);
    }

    Ok(())
}
