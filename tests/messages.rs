//! The package's messages, listed once for the application's translations.

use std::collections::BTreeSet;

use laravel_rust_api_tokens::MESSAGES;

#[laravel::test]
fn every_message_constant_is_listed_once_under_a_name_with_the_package_prefix() {
    let mut declared = BTreeSet::new();
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let source = std::fs::read_to_string(entry.path()).unwrap_or_default();
        for line in source.lines() {
            if let Some(rest) = line.strip_prefix("pub const ")
                && let Some((name, text)) = rest.split_once(": &str = \"")
                && name != "USER"
            {
                declared.insert((
                    format!("api_tokens_{}", name.to_lowercase()),
                    text.trim_end_matches("\";").replace("\\'", "'"),
                ));
            }
        }
    }
    let listed: BTreeSet<(String, String)> = MESSAGES
        .iter()
        .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
        .collect();

    assert_eq!(listed.len(), MESSAGES.len());
    assert_eq!(listed, declared);
}

#[laravel::test]
fn the_german_readme_translates_every_message() {
    let readme = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.de.md")).unwrap_or_default();

    for (name, text) in MESSAGES {
        assert!(readme.contains(&format!("\"{text}\": \"")), "{name}: {text}");
    }
}
