//! What the guard asks of the database that writes: the token itself, which a replica that lags still has after it was
//! revoked, and noting its use, which may fail. On SQLite files of the test's own, whatever `DATABASE_URL` says, as a
//! database refreshed for a test has no replica and ends its one transaction when a statement fails.

#[expect(dead_code, reason = "the shared test application; this binary takes only part of it")]
mod common;

use std::path::PathBuf;

use common::{READ_POSTS, User, token_for};
use laravel::db;
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};

/// Two SQLite files, the one that writes and a replica, deleted at the end.
struct Files {
    folder: PathBuf,
}

impl Files {
    fn of_the_test(name: &str) -> std::io::Result<Self> {
        let folder = std::env::temp_dir().join(format!("api-tokens-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;

        Ok(Self { folder })
    }

    fn url(&self, file: &str) -> String {
        format!("sqlite://{}?mode=rwc", self.folder.join(file).display())
    }

    /// The application writing to `writer`, and reading from `replica` where it is given.
    fn application(&self, replica: Option<&str>) -> Application {
        let application = common::on_its_own_connections(common::provider())
            .with_env("DATABASE_URL", self.url("writer"))
            .with_env("CACHE_STORE", "memory");

        match replica {
            Some(replica) => application.with_env("DB_READ_HOSTS", self.url(replica)).create(),
            None => application.create(),
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[laravel::test(app = common::create)]
async fn a_revoked_token_is_refused_while_a_replica_still_has_it(_app: Application) -> laravel::Result<()> {
    let files = Files::of_the_test("replica")?;
    let writer = files.application(None);
    let (kept, revoked) = writer
        .scope(async || {
            writer.command("migrate --force").await.assert_successful();
            let ada = User::named("Ada").await?;
            let kept = token_for(&ada, &[READ_POSTS]).await?;
            let revoked = token_for(&ada, &[READ_POSTS]).await?;
            let replica = files.folder.join("replica").display().to_string();
            db::query!("VACUUM INTO {replica}").statement().await?;
            let token = ApiToken::find_token(&revoked).await?.expect("the token");
            token.revoke().await?;
            Ok::<_, laravel::Error>((kept, revoked))
        })
        .await?;

    let app = files.application(Some("replica"));
    app.scope(async || {
        assert_eq!(ApiToken::query().count().await?, 2, "the replica still has both");
        app.get("/api/me").token(&kept).await.assert_ok();
        app.get("/api/me").token(&revoked).await.assert_unauthorized();
        assert!(ApiToken::find_token(&kept).await?.is_some());
        assert!(ApiToken::find_token(&revoked).await?.is_none());

        Ok(())
    })
    .await
}

#[laravel::test(app = common::create)]
async fn a_token_works_when_its_use_cant_be_noted(_app: Application) -> laravel::Result<()> {
    let files = Files::of_the_test("use")?;
    let app = files.application(None);
    app.scope(async || {
        app.command("migrate --force").await.assert_successful();
        let ada = User::named("Ada").await?;
        let token = token_for(&ada, &[READ_POSTS]).await?;
        db::query!(
            "CREATE TRIGGER refuse_the_use BEFORE UPDATE ON api_tokens
             BEGIN SELECT RAISE(ABORT, 'the use of a token is refused'); END"
        )
        .statement()
        .await?;

        app.get("/api/posts").token(&token).await.assert_ok();
        assert_eq!(ada.tokens().await?[0].last_used_at, None, "the trigger refused it");

        db::query!("DROP TRIGGER refuse_the_use").statement().await?;
        app.get("/api/posts").token(&token).await.assert_ok();
        assert!(ada.tokens().await?[0].last_used_at.is_some());

        Ok(())
    })
    .await
}
