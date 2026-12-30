//! A token asked for while its holder changes, each side on a connection of its own, as the application runs them: a
//! new password, or the holder switched off. Issuing holds the holder first and checks it under that lock, so no
//! token issued at that moment outlives the change, whichever of the two comes first. On a database of the test's
//! own (on SQLite a file of its own), as the test's usual one runs everything on one connection, where two requests
//! can't meet. Its own binary, as the stops are the process's.

#[expect(dead_code, reason = "the shared test application; this binary takes only part of it")]
mod common;

use std::sync::atomic::{AtomicBool, Ordering};

use common::{GO_ON, READ_POSTS, STOP_AFTER_HOLDING, STOP_AFTER_READING, STOPPED, User};
use laravel::db::{self, AssertSqlSafe, Driver};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::validation::InvalidInput;
use laravel_rust_api_tokens::{ApiToken, HOLDER_CHANGED, HasApiTokens, NewAccessToken};

/// Tests of this binary take turns, as they share the stops.
static TURN: AtomicBool = AtomicBool::new(false);

struct Turn;

impl Turn {
    async fn take() -> Self {
        while TURN.swap(true, Ordering::SeqCst) {
            laravel::task::sleep(10.milliseconds()).await;
        }
        Self
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        TURN.store(false, Ordering::SeqCst);
    }
}

/// The application at `DATABASE_URL`, which only makes and drops the test's database.
fn beside_the_test_database() -> Application {
    common::on_its_own_connections(common::provider()).create()
}

#[laravel::test(app = beside_the_test_database)]
async fn a_token_asked_for_before_a_new_password_is_refused_after_it(_app: Application) -> laravel::Result<()> {
    on_own_database("api_tokens_password_first_", async |_app| {
        let ada = User::named("Ada").await?;

        let (issued, changed, _) = Box::pin(race(&STOP_AFTER_READING, issue(&ada), new_password(ada.id))).await?;

        changed?;
        assert_eq!(refusal(issued).as_deref(), Some(HOLDER_CHANGED));
        assert_no_token_of(&ada).await
    })
    .await
}

#[laravel::test(app = beside_the_test_database)]
async fn a_new_password_waits_for_a_token_being_issued_and_ends_it(_app: Application) -> laravel::Result<()> {
    on_own_database("api_tokens_token_first_", async |app| {
        let ada = User::named("Ada").await?;

        let (issued, changed, waited) = Box::pin(race(&STOP_AFTER_HOLDING, issue(&ada), new_password(ada.id))).await?;

        changed?;
        // SQLite has no row locks: the new password goes through at once, and issuing, which read the row before it,
        // starts over and finds it changed.
        match issued {
            Ok(issued) => {
                assert!(waited || driver()? == Driver::Sqlite);
                assert_eq!(status_of(app, &issued).await, 401);
            }
            refused => assert_eq!(refusal(refused).as_deref(), Some(HOLDER_CHANGED)),
        }
        assert_no_token_of(&ada).await
    })
    .await
}

#[laravel::test(app = beside_the_test_database)]
async fn a_token_asked_for_before_its_holder_is_switched_off_is_refused(_app: Application) -> laravel::Result<()> {
    on_own_database("api_tokens_switched_off_", async |_app| {
        let ada = User::named("Ada").await?;

        let (issued, switched, _) = Box::pin(race(&STOP_AFTER_READING, issue(&ada), switch_off(ada.id))).await?;

        switched?;
        assert_eq!(refusal(issued).as_deref(), Some(HOLDER_CHANGED));
        // Switched on again, without a new mark: what was issued at that moment would work again.
        let mut ada = fresh(ada.id).await?;
        update!(ada { is_active: true }).await?;
        assert_no_token_of(&ada).await
    })
    .await
}

#[laravel::test(app = beside_the_test_database)]
async fn a_token_asked_for_while_nothing_changes_works(_app: Application) -> laravel::Result<()> {
    on_own_database("api_tokens_unchanged_", async |app| {
        let ada = User::named("Ada").await?;

        let (issued, _, waited) = Box::pin(race(&STOP_AFTER_HOLDING, issue(&ada), async { Ok(()) })).await?;

        assert!(!waited);
        assert_eq!(status_of(app, &issued?).await, 200);
        Ok(())
    })
    .await
}

#[laravel::test(app = beside_the_test_database)]
async fn a_token_asked_for_after_a_new_password_by_whoever_read_the_holder_since_works(
    _app: Application,
) -> laravel::Result<()> {
    on_own_database("api_tokens_password_before_", async |app| {
        let ada = User::named("Ada").await?;
        new_password(ada.id).await?;

        let issued = issue(&fresh(ada.id).await?).await?;

        assert_eq!(status_of(app, &issued).await, 200);
        Ok(())
    })
    .await
}

async fn issue(holder: &User) -> laravel::Result<NewAccessToken> {
    holder.create_token("Laptop").abilities([READ_POSTS]).await
}

/// A new password as an application sets it: the account's row held first, then written with its mark, from the moment
/// it is held, and the tokens revoked by the README's listener.
async fn new_password(id: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let Some(mut held) = User::query().filter(User::id.eq(id)).lock_for_update().first().await? else {
            return Err(laravel::Error::msg("the holder is gone"));
        };
        update!(held {
            password: "another secret",
            credentials_changed_at: Some(laravel::now().timestamp()),
        })
        .await?;

        Ok(())
    })
    .await
}

/// The holder switched off as an application does it: its row held, then switched off, then its tokens revoked.
async fn switch_off(id: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let Some(mut held) = User::query().filter(User::id.eq(id)).lock_for_update().first().await? else {
            return Err(laravel::Error::msg("the holder is gone"));
        };
        update!(held { is_active: false }).await?;
        held.revoke_tokens().await?;

        Ok(())
    })
    .await
}

/// Runs `issue` until it stops at `stop`, then `change` until it is done or has waited a second for a row, then lets
/// `issue` go on. Both answers, and whether `change` waited.
async fn race<A, B>(
    stop: &AtomicBool,
    issue: impl Future<Output = A>,
    change: impl Future<Output = laravel::Result<B>>,
) -> laravel::Result<(A, laravel::Result<B>, bool)> {
    STOPPED.store(false, Ordering::SeqCst);
    GO_ON.store(false, Ordering::SeqCst);
    stop.store(true, Ordering::SeqCst);
    let changed = AtomicBool::new(false);

    let changing = async {
        for _ in 0..500 {
            if STOPPED.load(Ordering::SeqCst) {
                break;
            }
            laravel::task::sleep(10.milliseconds()).await;
        }
        if !STOPPED.load(Ordering::SeqCst) {
            GO_ON.store(true, Ordering::SeqCst);
            return Err(laravel::Error::msg("issuing never stopped"));
        }
        let change = async {
            let answer = change.await;
            changed.store(true, Ordering::SeqCst);
            answer
        };
        let watch = async {
            for _ in 0..100 {
                if changed.load(Ordering::SeqCst) {
                    break;
                }
                laravel::task::sleep(10.milliseconds()).await;
            }
            let waited = !changed.load(Ordering::SeqCst);
            GO_ON.store(true, Ordering::SeqCst);
            waited
        };
        let (answer, waited) = laravel::task::join!(change, watch);

        Ok((answer, waited))
    };
    let (issued, changing) = laravel::task::join!(issue, changing);
    let (changed, waited) = changing?;

    Ok((issued, changed, waited))
}

/// The message under `name` of a refused token; none when it was issued.
fn refusal(issued: laravel::Result<NewAccessToken>) -> Option<String> {
    let error = issued.err()?;

    error
        .downcast_ref::<InvalidInput>()?
        .errors()
        .get("name")?
        .first()
        .cloned()
}

async fn status_of(app: &Application, issued: &NewAccessToken) -> u16 {
    app.get("/api/me")
        .token(issued.plain_text_token.expose())
        .await
        .status()
        .as_u16()
}

/// That `holder` has no token left.
async fn assert_no_token_of(holder: &User) -> laravel::Result<()> {
    let tokens = ApiToken::query()
        .filter(ApiToken::holder_type.eq(holder.holder_kind()))
        .filter(ApiToken::holder_id.eq(holder.id))
        .count()
        .await?;
    assert_eq!(tokens, 0);

    Ok(())
}

async fn fresh(id: i64) -> laravel::Result<User> {
    User::query()
        .find(id)
        .await?
        .ok_or_else(|| laravel::Error::msg("the holder is gone"))
}

fn driver() -> laravel::Result<Driver> {
    Ok(db::default_connection()?.driver())
}

/// Runs `race` on a database of its own, made and dropped beside the one at `DATABASE_URL`; on SQLite, which keeps a
/// database in a file, a file of its own.
async fn on_own_database(
    prefix: &str,
    race: impl AsyncFnOnce(&Application) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let _turn = Turn::take().await;
    let name = format!("{prefix}{}", std::process::id());
    let file = std::env::temp_dir().join(format!("{name}.sqlite"));
    let url = std::env::var("DATABASE_URL").unwrap_or_default();
    let own_url = if driver()? == Driver::Sqlite {
        let _ = std::fs::remove_file(&file);
        format!("sqlite://{}?mode=rwc", file.display())
    } else {
        run(&format!("DROP DATABASE IF EXISTS {name}")).await?;
        run(&format!("CREATE DATABASE {name}")).await?;
        database_url_named(&url, &name)
    };

    let app = common::on_its_own_connections(common::provider())
        .with_env("DATABASE_URL", own_url)
        .with_env("CACHE_STORE", "memory")
        .create();
    let raced = Box::pin(app.scope(async || {
        app.command("migrate --force").await.assert_successful();
        Box::pin(race(&app)).await
    }))
    .await;
    drop(app);

    if driver()? == Driver::Sqlite {
        let _ = std::fs::remove_file(&file);
    } else if driver()? == Driver::Postgres {
        run(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)")).await?;
    } else {
        run(&format!("DROP DATABASE IF EXISTS {name}")).await?;
    }

    raced
}

/// `url` with the database `name` in place of its own; what follows the path stays.
fn database_url_named(url: &str, name: &str) -> String {
    let (address, parameters) = url.split_at(url.find('?').unwrap_or(url.len()));
    let server = address.rsplit_once('/').map_or(address, |(server, _)| server);

    format!("{server}/{name}{parameters}")
}

/// Runs `sql`, a statement on a database's name, which no query can bind.
async fn run(sql: &str) -> laravel::Result<()> {
    db::default_connection()?
        .query(AssertSqlSafe(sql.to_owned()))
        .statement()
        .await?;

    Ok(())
}
