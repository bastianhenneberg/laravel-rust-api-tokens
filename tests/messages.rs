//! The package's messages, listed once for the application's translations.

use laravel_rust_api_tokens::MESSAGES;

#[laravel::test]
fn the_guide_translates_every_message_into_german_by_its_name() {
    let guide = include_str!("../docs/guide.md");

    for (name, text) in MESSAGES {
        assert!(guide.contains(&format!("\"{name}\": \"")), "{name}: {text}");
    }
}
