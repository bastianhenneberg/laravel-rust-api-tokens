mod common;
#[path = "common/robot.rs"]
mod robot;

use common::{ADMINISTER, READ_POSTS, User, WRITE_POSTS, token_for};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use laravel_rust_api_tokens::{
    ABILITY_NOT_GRANTABLE, Ability, ApiToken, HasApiTokens, LIFETIME_OUT_OF_RANGE, TOO_MANY_TOKENS, UNKNOWN_ABILITY,
    revoke_tokens_of, stored_holder_id, text, token_use_of,
};
use robot::Robot;

/// The first message under `field` of a refused token; none when it was issued.
fn refusal(result: laravel::Result<impl std::fmt::Debug>, field: &str) -> Option<String> {
    let error = result.err()?;

    error
        .downcast_ref::<InvalidInput>()?
        .errors()
        .get(field)?
        .first()
        .cloned()
}

#[laravel::test(app = common::create)]
async fn a_token_is_stored_as_a_hash_and_shown_once_with_prefix_and_checksum(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;

    let issued = ada.create_token("  iPhone  ").abilities([READ_POSTS]).await?;

    let plain = issued.plain_text_token.expose();
    assert!(plain.starts_with(&format!("test_{}_", issued.token.id)), "{plain}");
    assert_eq!(plain.len(), format!("test_{}_", issued.token.id).len() + 46);
    assert_eq!(issued.token.name, "iPhone");
    assert_eq!(issued.token.abilities.0, ["posts:read"]);
    assert_eq!(issued.token.holder_type, "user");
    assert_eq!(issued.token.holder_id, ada.id);
    assert_eq!(issued.token.expires_at, laravel::now().plus(90.days()).timestamp());
    assert!(!format!("{issued:?}").contains(plain));
    assert_eq!(format!("{:?}", issued.plain_text_token), "PlainSecret([removed])");
    let stored: String = laravel::db::table("api_tokens")
        .select(["secret_hash"])
        .first::<(String,)>()
        .await?
        .map_or_default(|(hash,)| hash);
    assert_eq!(stored.len(), 64);
    assert!(!plain.contains(&stored));

    Ok(())
}

#[laravel::test(app = common::create)]
async fn every_token_expires_at_most_after_the_longest_lifetime(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;

    let year = ada.create_token("year").expires_in_days(365).await?;
    assert_eq!(year.token.expires_at, laravel::now().plus(365.days()).timestamp());

    for days in [0, 366] {
        let refused = ada.create_token("too long").expires_in_days(days).await;
        assert_eq!(
            refusal(refused, "expires_in_days").as_deref(),
            Some(LIFETIME_OUT_OF_RANGE)
        );
    }

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_token_gets_only_declared_abilities_its_holder_may_give(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    let unknown = ada.create_token("phone").abilities_named(["posts:delete"]).await;
    assert_eq!(refusal(unknown, "abilities").as_deref(), Some(UNKNOWN_ABILITY));

    let undeclared = ada
        .create_token("phone")
        .abilities([Ability::new("posts:delete", text!("Delete posts"))])
        .await;
    assert_eq!(refusal(undeclared, "abilities").as_deref(), Some(UNKNOWN_ABILITY));

    let not_hers = ada.create_token("phone").abilities([ADMINISTER]).await;
    assert_eq!(refusal(not_hers, "abilities").as_deref(), Some(ABILITY_NOT_GRANTABLE));

    let everything = ada.create_token("phone").every_ability().await;
    assert_eq!(refusal(everything, "abilities").as_deref(), Some(ABILITY_NOT_GRANTABLE));

    let mut ada = ada;
    update!(ada { is_admin: true }).await?;
    ada.create_token("phone")
        .abilities([ADMINISTER])
        .abilities_named(["*"])
        .await?;
    assert_eq!(ApiToken::query().count().await?, 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn abilities_are_kept_once_each_in_order(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    let issued = ada
        .create_token("phone")
        .abilities([WRITE_POSTS, READ_POSTS, WRITE_POSTS])
        .await?;

    assert_eq!(issued.token.abilities.0, ["posts:read", "posts:write"]);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_name_is_required_short_and_without_invisible_characters(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;

    let refused_names = [
        "   ",
        &"x".repeat(256),
        "evil\u{202E}name",
        "nul\0",
        "line\u{2028}break",
        "para\u{2029}graph",
        "\u{115F}",
        "\u{1160}",
        "\u{3164}",
        "\u{FFA0}",
        "\u{2800}",
        "\u{034F}",
        "Ada\u{034F}",
        "\u{FE0F}",
        "\u{200B}",
        "\u{00AD}",
        "\u{FFF9}",
    ];
    for name in refused_names {
        let refused = ada.create_token(name).await;
        assert!(refusal(refused, "name").is_some(), "{name:?}");
    }
    ada.create_token("👩‍💻 laptop").await?;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holder_has_only_so_many_working_tokens(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    for name in ["one", "two", "three"] {
        ada.create_token(name).expires_in_days(1).await?;
    }

    let fourth = ada.create_token("four").await;
    assert_eq!(refusal(fourth, "name").as_deref(), Some(TOO_MANY_TOKENS));

    // Expired tokens open nothing and don't count, from the moment they expire.
    app.travel(1.days());
    ada.create_token("four").await?;
    // ...nor do another holder's.
    User::named("Bob").await?.create_token("bob's").await?;

    Ok(())
}

#[laravel::test(app = common::create)]
async fn tokens_belong_to_a_kind_of_holder(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let robot = Robot::numbered(ada.id);
    ada.create_token("ada's").await?;
    robot.create_token("robot's").await?;

    assert_eq!(ada.tokens().await?.len(), 1);
    assert_eq!(robot.tokens().await?[0].holder_type, "robot");

    assert_eq!(robot.revoke_tokens().await?, 1);
    assert!(robot.tokens().await?.is_empty());
    assert_eq!(ada.tokens().await?.len(), 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn two_kinds_of_holder_with_the_same_id_keep_their_own_tokens(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let robot = Robot::numbered(ada.id);
    ada.create_token("ada's").await?;
    robot.create_token("robot's").await?;

    assert_eq!(robot.revoke_tokens().await?, 1);
    assert_eq!(ada.tokens().await?[0].name, "ada's");

    robot.create_token("robot's").await?;
    assert_eq!(ada.revoke_tokens().await?, 1);
    assert_eq!(robot.tokens().await?[0].name, "robot's");
    assert!(ada.tokens().await?.is_empty());

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holder_whose_key_doesnt_fit_a_signed_64_bit_integer_gets_no_token(_app: Application) -> laravel::Result<()> {
    let beyond = Robot(u64::MAX);

    let refused = beyond
        .create_token("robot's")
        .await
        .expect_err("a token for a key beyond i64");
    assert!(refused.to_string().contains("signed 64-bit integer"), "{refused}");
    let listed = beyond.tokens().await.expect_err("tokens of a key beyond i64");
    assert!(listed.to_string().contains("signed 64-bit integer"), "{listed}");
    let unstored = stored_holder_id(&beyond).expect_err("a key beyond i64");
    assert!(unstored.to_string().contains("signed 64-bit integer"), "{unstored}");
    let unread = token_use_of(std::slice::from_ref(&beyond))
        .await
        .expect_err("the use of a key beyond i64");
    assert!(unread.to_string().contains("signed 64-bit integer"), "{unread}");
    let unrevoked = revoke_tokens_of(&[beyond])
        .await
        .expect_err("revoking a key beyond i64");
    assert!(unrevoked.to_string().contains("signed 64-bit integer"), "{unrevoked}");
    assert_eq!(stored_holder_id(&Robot(42))?, 42);
    assert_eq!(ApiToken::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_holders_tokens_are_listed_newest_first_and_revoked_together(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    ada.create_token("first").await?;
    ada.create_token("second").await?;
    bob.create_token("bob's").await?;

    let names: Vec<String> = ada.tokens().await?.into_iter().map(|token| token.name).collect();
    assert_eq!(names, ["second", "first"]);

    let third = token_for(&ada, &[]).await?;
    assert!(third.starts_with("test_"));
    assert_eq!(ada.revoke_tokens().await?, 3);
    assert!(ada.tokens().await?.is_empty());
    assert_eq!(bob.tokens().await?.len(), 1);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn pruning_deletes_tokens_long_expired(app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    ada.create_token("short").expires_in_days(1).await?;
    ada.create_token("long").expires_in_days(30).await?;

    app.travel(1.days().hours(12));
    assert_eq!(laravel_rust_api_tokens::prune_expired(24).await?, 0);
    app.travel(1.days());
    assert_eq!(laravel_rust_api_tokens::prune_expired(24).await?, 1);
    assert_eq!(ada.tokens().await?[0].name, "long");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_use_of_many_holders_tokens_is_read_at_once_in_their_order(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let cleo = User::named("Cleo").await?;
    let robot = Robot::numbered(ada.id);
    let in_use = ada.create_token("used").await?.token;
    ada.create_token("unused").await?;
    ada.create_token("expired").expires_in_days(1).await?;
    cleo.create_token("cleo's").await?;
    robot.create_token("robot's").await?;
    let earlier = laravel::now().minus(2.hours()).timestamp();
    ApiToken::query()
        .filter(ApiToken::id.eq(in_use.id))
        .update()
        .last_used_at(earlier)
        .await?;
    app.travel(2.days());

    let use_of_each = token_use_of(&[bob, ada.clone(), cleo, ada]).await?;

    let counted: Vec<(u64, Option<Timestamp>)> =
        use_of_each.iter().map(|used| (used.count, used.last_used_at)).collect();
    assert_eq!(counted, [(0, None), (3, Some(earlier)), (1, None), (3, Some(earlier))]);
    assert_eq!(token_use_of(&[robot]).await?[0].count, 1);
    assert_eq!(token_use_of::<User>(&[]).await?.len(), 0);

    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_tokens_of_many_holders_are_revoked_at_once_and_only_theirs(_app: Application) -> laravel::Result<()> {
    let ada = User::named("Ada").await?;
    let bob = User::named("Bob").await?;
    let cleo = User::named("Cleo").await?;
    let robot = Robot::numbered(ada.id);
    ada.create_token("one").await?;
    ada.create_token("two").await?;
    bob.create_token("bob's").await?;
    cleo.create_token("cleo's").await?;
    robot.create_token("robot's").await?;

    assert_eq!(revoke_tokens_of(&[ada.clone(), bob.clone()]).await?, 3);

    assert!(ada.tokens().await?.is_empty());
    assert!(bob.tokens().await?.is_empty());
    assert_eq!(cleo.tokens().await?.len(), 1);
    assert_eq!(robot.tokens().await?[0].name, "robot's");
    assert_eq!(revoke_tokens_of(std::slice::from_ref(&robot)).await?, 1);
    assert_eq!(cleo.tokens().await?.len(), 1);
    assert_eq!(revoke_tokens_of::<User>(&[]).await?, 0);

    Ok(())
}
