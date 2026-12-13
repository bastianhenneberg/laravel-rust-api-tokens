//! The package's messages, listed once for the application's translations.

use laravel_rust_api_tokens::MESSAGES;

#[laravel::test]
fn the_german_readme_translates_every_message_by_its_name() {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.de.md")).unwrap_or_default();

    for (name, text) in MESSAGES {
        assert!(readme.contains(&format!("\"{name}\": \"")), "{name}: {text}");
    }
}
