//! The limit on a holder's tokens holds when tokens are issued at the same moment: counting and storing run in one
//! transaction, under a lock for the holder: Postgres's advisory lock, MySQL's lock on the holder's rows and the gap
//! after them, SQLite's single writer. Its own binary, as `db::listen` hears every query of the process.
//!
//! All queries of a test share one connection, so two tokens issued "at once" here run one after the other; the tests
//! check the lock itself instead.

mod common;
#[path = "common/robot.rs"]
mod robot;

use std::sync::{Arc, Mutex, PoisonError};

use common::{User, token_for};
use laravel::db::{self, Driver};
use laravel::testing::prelude::*;
use laravel_rust_api_tokens::HasApiTokens;
use robot::Robot;

/// The SQL of every query from now on, in lowercase, as the application runs it.
fn record_queries() -> Arc<Mutex<Vec<String>>> {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&queries);
    db::listen(move |query| {
        recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(as_the_application_runs_it(query.sql.to_lowercase()));
    });
    queries
}

/// The statement as the application runs it. A test runs in a transaction of its own, so each transaction of the
/// package is a savepoint in it, one level deeper than in the application: the first is the application's own
/// `begin`, `commit` or `rollback`.
fn as_the_application_runs_it(statement: String) -> String {
    let level = |rest: &str| rest.strip_prefix("laravel_savepoint_")?.parse::<u32>().ok();
    let (verb, rest) = if let Some(rest) = statement.strip_prefix("release savepoint ") {
        ("release savepoint", rest)
    } else if let Some(rest) = statement.strip_prefix("rollback to savepoint ") {
        ("rollback to savepoint", rest)
    } else if let Some(rest) = statement.strip_prefix("savepoint ") {
        ("savepoint", rest)
    } else {
        return statement;
    };
    match (verb, level(rest)) {
        ("savepoint", Some(1)) => "begin".to_owned(),
        ("release savepoint", Some(1)) => "commit".to_owned(),
        ("rollback to savepoint", Some(1)) => "rollback".to_owned(),
        (verb, Some(level)) => format!("{verb} laravel_savepoint_{}", level - 1),
        (_, None) => statement,
    }
}

#[laravel::test(app = common::create)]
async fn a_token_is_counted_and_stored_in_one_transaction_after_the_holders_lock(
    _app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let queries = record_queries();

    token_for(&ada, &[]).await?;

    let count = r#"select count(*) as "aggregate" from "api_tokens" where "api_tokens"."holder_type" = $1 and "api_tokens"."holder_id" = $2 and "api_tokens"."resource" is null and "api_tokens"."expires_at" > $3"#;
    let insert = r#"insert into "api_tokens" ("holder_type", "holder_id", "name", "secret_hash", "issued_without_checksum", "abilities", "expires_at", "resource", "created_at", "updated_at") values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) returning "id", "holder_type", "holder_id", "name", "secret_hash", "issued_without_checksum", "abilities", "expires_at", "resource", "last_used_at", "created_at", "updated_at""#;
    let count_locked = "select count(*) as `aggregate` from (select null as `aggregate_value` from `api_tokens` where `api_tokens`.`holder_type` = ? and `api_tokens`.`holder_id` = ? and `api_tokens`.`resource` is null and `api_tokens`.`expires_at` > ? for update) as `aggregate_table`";
    let insert_unquoted = "insert into `api_tokens` (`holder_type`, `holder_id`, `name`, `secret_hash`, `issued_without_checksum`, `abilities`, `expires_at`, `resource`, `created_at`, `updated_at`) values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
    let insert_returning = format!(
        "{insert_unquoted} returning `id`, `holder_type`, `holder_id`, `name`, `secret_hash`, `issued_without_checksum`, `abilities`, `expires_at`, `resource`, `last_used_at`, `created_at`, `updated_at`"
    );
    // The holder's own row first, as the application's `hold_token_holder` locks it: a new password writes it too.
    let holder = r#"select "users"."id", "users"."name", "users"."password", "users"."remember_token", "users"."is_active", "users"."is_admin", "users"."credentials_changed_at" from "users" where "users"."id" = $1 limit 1 for update"#;
    let holder_unquoted = "select `users`.`id`, `users`.`name`, `users`.`password`, `users`.`remember_token`, `users`.`is_active`, `users`.`is_admin`, `users`.`credentials_changed_at` from `users` where `users`.`id` = ? limit 1";
    let holder_locked = format!("{holder_unquoted} for update");
    let expected = match db::default_connection()?.driver() {
        Driver::Postgres => vec![
            "begin",
            holder,
            "select pg_advisory_xact_lock(hashtextextended($1, 0))",
            count,
            insert,
            "commit",
        ],
        // MySQL returns no rows from an insert, so the token is read back.
        Driver::MySql => vec![
            "begin",
            &holder_locked,
            count_locked,
            insert_unquoted,
            "select `api_tokens`.`id`, `api_tokens`.`holder_type`, `api_tokens`.`holder_id`, `api_tokens`.`name`, `api_tokens`.`secret_hash`, `api_tokens`.`issued_without_checksum`, `api_tokens`.`abilities`, `api_tokens`.`expires_at`, `api_tokens`.`resource`, `api_tokens`.`last_used_at`, `api_tokens`.`created_at`, `api_tokens`.`updated_at` from `api_tokens` where `api_tokens`.`id` = ? limit 1",
            "commit",
        ],
        Driver::MariaDb => vec!["begin", &holder_locked, count_locked, &insert_returning, "commit"],
        // SQLite has no row locks: one writer at a time holds the whole database.
        Driver::Sqlite => vec![
            "begin",
            holder_unquoted,
            "select count(*) as `aggregate` from `api_tokens` where `api_tokens`.`holder_type` = ? and `api_tokens`.`holder_id` = ? and `api_tokens`.`resource` is null and `api_tokens`.`expires_at` > ?",
            &insert_returning,
            "commit",
        ],
    };

    assert_eq!(*queries.lock().unwrap_or_else(PoisonError::into_inner), expected);

    Ok(())
}

#[laravel::test(app = common::create)]
#[expect(clippy::print_stderr, reason = "a test that runs nothing on this database says so")]
async fn the_lock_is_one_per_holder_by_kind_and_key(_app: Application) -> laravel::Result<()> {
    // Only Postgres locks a key of the package's choosing; MySQL and MariaDB lock the rows the count reads.
    if db::default_connection()?.driver() != Driver::Postgres {
        eprintln!("skipped except on Postgres: only there the lock is a key of the package's choosing");
        return Ok(());
    }
    let ada = User::named("Ada").await?;
    let robot = Robot::numbered(ada.id);

    ada.create_token("one").await?;
    ada.create_token("two").await?;
    robot.create_token("one").await?;

    // The test runs in a transaction of its own, so the locks its tokens took are still held.
    let held = db::query!(
        "SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND pid = pg_backend_pid() AND granted \
         AND ((classid::bigint << 32) | objid::bigint) IN \
         (hashtextextended('api_tokens:user:' || {ada.id}, 0), hashtextextended('api_tokens:robot:' || {ada.id}, 0))"
    )
    .scalar::<i64>()
    .await?;
    let advisory = db::query!("SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND pid = pg_backend_pid()")
        .scalar::<i64>()
        .await?;

    assert_eq!(held, Some(2));
    assert_eq!(advisory, Some(2));

    Ok(())
}
