//! The token page a browser gets with the `ui` feature, and the command that writes its files into the application.
#![cfg(feature = "ui")]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{ADMINISTER, PASSWORD, READ_POSTS, User, WRITE_POSTS, token_for};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens, assert_ui_current};
use serde_json::json;

/// The test application where the page is, so the types are generated for it.
fn in_the_crates_directory() -> Application {
    common::configure(common::provider())
        .with_env("APP_BASE_PATH", env!("CARGO_MANIFEST_DIR"))
        .create()
}

/// The TypeScript the page reads its props from, as `wayfinder:generate` writes it into an application: checked in at
/// `resources/js/wayfinder`, so the page is type-checked here. `API_TOKENS_BLESS=1` writes it anew.
#[laravel::test(app = in_the_crates_directory)]
async fn the_types_of_the_page_are_current(app: Application) -> laravel::Result<()> {
    let command = if std::env::var_os("API_TOKENS_BLESS").is_some() {
        "wayfinder:generate"
    } else {
        "wayfinder:generate --check"
    };

    app.command(command).await.assert_successful();

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_page_lists_the_users_tokens_and_what_a_new_one_may_get(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let phone = ada
        .create_token("phone")
        .abilities([READ_POSTS])
        .expires_in_days(1)
        .await?
        .token;
    ada.create_token("laptop").await?;
    User::named("Bob").await?.create_token("bob's").await?;
    app.travel(2.days());

    app.get("/settings/api-tokens")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .component("vendor/api-tokens/tokens/Index")
        .has_count("tokens", 2)
        .equals("tokens.0.name", "laptop")
        .equals("tokens.0.expired", false)
        .equals("tokens.1.name", "phone")
        .equals("tokens.1.expired", true)
        .equals(
            "tokens.1.abilities",
            json!([{ "name": "posts:read", "label": "Read posts" }]),
        )
        .satisfies("tokens.1.revoke", |href: String| {
            href.ends_with(&format!("/settings/api-tokens/{}", phone.id))
        })
        .missing("tokens.0.secret_hash")
        // Only what Ada may give: not the administrator's ability.
        .equals(
            "abilities",
            json!([
                { "name": "posts:read", "label": "Read posts", "preselected": true },
                { "name": "posts:write", "label": "Write posts", "preselected": false },
            ]),
        )
        .equals("lifetimes", json!([7, 30, 90, 365]))
        .equals("lifetime", 90)
        .satisfies("store", |href: String| href.ends_with("/settings/api-tokens"))
        .satisfies("revoke_all", |href: String| href.ends_with("/settings/api-tokens"));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_from_before_the_credentials_changed_shows_as_expired(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    ada.create_token("before").await?;
    app.travel(1.minute());
    update!(ada {
        credentials_changed_at: Some(laravel::now().timestamp())
    })
    .await?;
    app.travel(1.minute());
    ada.create_token("after").await?;

    app.get("/settings/api-tokens")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .equals("tokens.0.name", "after")
        .equals("tokens.0.expired", false)
        .equals("tokens.1.name", "before")
        .equals("tokens.1.expired", true);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_administrator_may_give_every_declared_ability(app: Application) -> laravel::Result<()> {
    let mut ada = User::named("Ada").await?;
    update!(ada { is_admin: true }).await?;

    app.get("/settings/api-tokens")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .has_count("abilities", 3)
        .equals("abilities.2.name", ADMINISTER.name());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_new_token_is_shown_once_with_a_toast(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    app.post("/settings/api-tokens")
        .acting_as(&ada)
        .form([
            ("name", "Deployment"),
            ("abilities[]", READ_POSTS.name()),
            ("abilities[]", WRITE_POSTS.name()),
            ("expires_in_days", "7"),
            ("current_password", PASSWORD),
        ])
        .follow_redirects()
        .await
        .assert_header("cache-control", "no-store")
        .assert_inertia()
        .component("vendor/api-tokens/tokens/Index")
        .flash("toast", json!({ "type": "success", "message": "api-tokens.created" }))
        .flash("api_token.name", "Deployment")
        .has_flash("api_token.plain_text_token")
        .has_count("tokens", 1);

    let token = ApiToken::query().first_or_fail().await?;
    assert_eq!(token.abilities.0, ["posts:read", "posts:write"]);
    app.get("/settings/api-tokens")
        .acting_as(&ada)
        .await
        .assert_inertia()
        .missing_flash("api_token");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_wrong_password_goes_back_with_the_error_and_issues_nothing(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    app.post("/settings/api-tokens")
        .acting_as(&ada)
        .from("/settings/api-tokens")
        .form([("name", "Deployment"), ("current_password", "wrong")])
        .await
        .assert_redirect_back_with_errors(&["current_password"]);
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn revoking_from_the_page_answers_with_a_toast(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let phone = ada.create_token("phone").await?.token;
    let laptop = token_for(&ada, &[]).await?;

    app.delete(format!("/settings/api-tokens/{}", phone.id))
        .acting_as(&ada)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast", json!({ "type": "success", "message": "api-tokens.revoked" }))
        .has_count("tokens", 1);
    app.get("/api/me").token(&laptop).await.assert_ok();

    app.delete("/settings/api-tokens")
        .acting_as(&ada)
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            json!({ "type": "success", "message": "api-tokens.all_revoked" }),
        )
        .has_count("tokens", 0);
    app.get("/api/me").token(&laptop).await.assert_unauthorized();

    Ok(())
}

/// The shadcn/ui components the page uses, as an application that has them keeps them.
const SHADCN: [&str; 8] = [
    "badge",
    "button",
    "checkbox",
    "dialog",
    "field",
    "input",
    "label",
    "radio-group",
];

fn base_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// An application in a folder of its own, emptied at the start of each run.
fn in_folder(name: &str) -> Application {
    let _ = fs::remove_dir_all(base_path(name));
    common::configure(common::provider())
        .with_envs([("APP_BASE_PATH", base_path(name).to_string_lossy().into_owned())])
        .create()
}

fn shadcn_components(js: &Path, names: &[&str]) -> std::io::Result<()> {
    fs::create_dir_all(js.join("components/ui"))?;
    for name in names {
        fs::write(js.join(format!("components/ui/{name}.tsx")), "export {};")?;
    }

    Ok(())
}

fn with_shadcn() -> Application {
    in_folder("api-tokens-ui")
}

#[laravel::test(app = with_shadcn)]
async fn the_command_writes_the_page_and_replaces_an_older_copy(app: Application) -> laravel::Result<()> {
    let js = base_path("api-tokens-ui").join("resources/js");
    shadcn_components(&js, &SHADCN)?;
    let left_over = js.join("vendor/api-tokens/old/Removed.tsx");
    fs::create_dir_all(left_over.parent().expect("a folder"))?;
    fs::write(
        &left_over,
        "// Generated by laravel-rust-api-tokens 0.0.1. Don't edit this file.\n",
    )?;
    fs::write(js.join("app.tsx"), "// the application's own")?;

    app.command("api-tokens:ui").await.assert_successful();

    assert!(!left_over.exists());
    assert!(!js.join("vendor/api-tokens/old").exists());
    assert_eq!(fs::read_to_string(js.join("app.tsx"))?, "// the application's own");
    let index = fs::read_to_string(js.join("pages/vendor/api-tokens/tokens/Index.tsx"))?;
    assert!(index.starts_with("// Generated by laravel-rust-api-tokens "), "{index}");
    assert_ui_current(&js);

    fs::write(js.join("vendor/api-tokens/i18n.ts"), "// changed by hand")?;
    let outdated = std::panic::catch_unwind(|| assert_ui_current(&js)).expect_err("a changed file");
    let message = outdated.downcast_ref::<String>().expect("a message");
    assert!(message.contains("vendor/api-tokens/i18n.ts"), "{message}");
    assert!(message.ends_with("Run `laravel api-tokens:ui`."), "{message}");

    Ok(())
}

fn without_dialog() -> Application {
    in_folder("api-tokens-ui-without-dialog")
}

#[laravel::test(app = without_dialog)]
async fn the_command_names_the_missing_shadcn_components_and_writes_nothing(app: Application) -> laravel::Result<()> {
    let js = base_path("api-tokens-ui-without-dialog").join("resources/js");
    shadcn_components(&js, &["badge", "button", "checkbox", "field", "input", "label"])?;

    app.command("api-tokens:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("dialog, radio-group")
        .assert_error_output_contains("`npx shadcn@latest add dialog radio-group`");

    assert!(!js.join("pages/vendor/api-tokens").exists());

    Ok(())
}

fn with_own_files() -> Application {
    in_folder("api-tokens-ui-own-files")
}

#[laravel::test(app = with_own_files)]
async fn the_command_replaces_no_file_of_the_applications_own(app: Application) -> laravel::Result<()> {
    let js = base_path("api-tokens-ui-own-files").join("resources/js");
    shadcn_components(&js, &SHADCN)?;
    let own_page = js.join("pages/vendor/api-tokens/tokens/Index.tsx");
    fs::create_dir_all(own_page.parent().expect("a folder"))?;
    fs::write(&own_page, "// my own tokens page")?;
    let own_note = js.join("vendor/api-tokens/notes.md");
    fs::create_dir_all(own_note.parent().expect("a folder"))?;
    fs::write(&own_note, "mine")?;

    app.command("api-tokens:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("pages/vendor/api-tokens/tokens/Index.tsx")
        .assert_error_output_contains("doesn't start with the line that says the command wrote it")
        .assert_error_output_contains("Move or delete it, then run `laravel api-tokens:ui` again.");

    assert_eq!(fs::read_to_string(&own_page)?, "// my own tokens page");
    assert!(!js.join("vendor/api-tokens/i18n.ts").exists());

    fs::remove_file(&own_page)?;
    app.command("api-tokens:ui").await.assert_successful();
    assert_eq!(fs::read_to_string(&own_note)?, "mine");

    Ok(())
}

fn with_links() -> Application {
    in_folder("api-tokens-ui-links")
}

#[cfg(unix)]
#[laravel::test(app = with_links)]
async fn the_command_writes_through_no_symbolic_link(app: Application) -> laravel::Result<()> {
    use std::os::unix::fs::symlink;

    let base = base_path("api-tokens-ui-links");
    let js = base.join("resources/js");
    shadcn_components(&js, &SHADCN)?;
    let elsewhere = base.join("elsewhere");
    fs::create_dir_all(&elsewhere)?;
    fs::create_dir_all(js.join("vendor"))?;
    symlink(&elsewhere, js.join("vendor/api-tokens"))?;

    app.command("api-tokens:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("vendor/api-tokens (a symbolic link");

    assert_eq!(fs::read_dir(&elsewhere)?.count(), 0);
    assert!(!js.join("pages/vendor/api-tokens").exists());

    fs::remove_file(js.join("vendor/api-tokens"))?;
    let index = js.join("pages/vendor/api-tokens/tokens/Index.tsx");
    fs::create_dir_all(index.parent().expect("a folder"))?;
    let target = elsewhere.join("target.tsx");
    fs::write(&target, "// elsewhere")?;
    symlink(
        &target,
        js.join("pages/vendor/api-tokens/tokens/Index.tsx.api-tokens-tmp"),
    )?;

    app.command("api-tokens:ui")
        .await
        .assert_failed()
        .assert_error_output_contains("Index.tsx.api-tokens-tmp (a symbolic link");

    assert_eq!(fs::read_to_string(&target)?, "// elsewhere");
    assert!(!index.exists());

    Ok(())
}
