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

/// The SQL of every query from now on, in lowercase.
fn record_queries() -> Arc<Mutex<Vec<String>>> {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&queries);
    db::listen(move |query| {
        recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(query.sql.to_lowercase());
    });
    queries
}

#[laravel::test(app = common::create)]
async fn a_token_is_counted_and_stored_in_one_transaction_after_the_holders_lock(
    _app: Application,
) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let queries = record_queries();

    token_for(&ada, &[]).await?;

    let count = r#"select count(*) as "aggregate" from "api_tokens" where "api_tokens"."holder_type" = $1 and "api_tokens"."holder_id" = $2 and "api_tokens"."resource" is null and "api_tokens"."expires_at" > $3"#;
    let insert = r#"insert into "api_tokens" ("holder_type", "holder_id", "name", "secret_hash", "issued_without_checksum", "abilities", "expires_at", "resource", "created_at", "updated_at") values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) returning *"#;
    let count_locked = "select count(*) as `aggregate` from (select null as `aggregate_value` from `api_tokens` where `api_tokens`.`holder_type` = ? and `api_tokens`.`holder_id` = ? and `api_tokens`.`resource` is null and `api_tokens`.`expires_at` > ? for update) as `aggregate_table`";
    let insert_unquoted = "insert into `api_tokens` (`holder_type`, `holder_id`, `name`, `secret_hash`, `issued_without_checksum`, `abilities`, `expires_at`, `resource`, `created_at`, `updated_at`) values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
    let insert_returning = format!("{insert_unquoted} returning *");
    let expected = match db::default_connection()?.driver() {
        Driver::Postgres => vec![
            "begin",
            "select pg_advisory_xact_lock(hashtextextended($1, 0))",
            count,
            insert,
            "commit",
        ],
        // MySQL returns no rows from an insert, so the token is read back.
        Driver::MySql => vec![
            "begin",
            count_locked,
            insert_unquoted,
            "select `api_tokens`.* from `api_tokens` where `api_tokens`.`id` = ? limit 1",
            "commit",
        ],
        Driver::MariaDb => vec!["begin", count_locked, &insert_returning, "commit"],
        Driver::Sqlite => vec![
            "begin",
            "select count(*) as `aggregate` from `api_tokens` where `api_tokens`.`holder_type` = ? and `api_tokens`.`holder_id` = ? and `api_tokens`.`resource` is null and `api_tokens`.`expires_at` > ?",
            &insert_returning,
            "commit",
        ],
    };

    assert_eq!(*queries.lock().unwrap_or_else(PoisonError::into_inner), expected);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_lock_is_one_per_holder_by_kind_and_key(_app: Application) -> laravel::Result<()> {
    // Only Postgres locks a key of the package's choosing; MySQL and MariaDB lock the rows the count reads.
    if db::default_connection()?.driver() != Driver::Postgres {
        return Ok(());
    }
    let ada = User::named("Ada").await?;
    let robot = Robot::numbered(ada.id);

    ada.create_token("one").await?;
    ada.create_token("two").await?;
    robot.create_token("one").await?;

    // The test runs in a transaction of its own, so the locks its tokens took are still held...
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
