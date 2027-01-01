# Requirements

- Rust 1.99 or newer
- `laravel-rust` 0.7 with a database driver, and the `features` table (`laravel::feature::table!()`), where the
  package's switch is kept. PostgreSQL, MySQL 8.4, MariaDB 11.8 and SQLite are tested.

| Feature | Default | What it does |
| --- | --- | --- |
| `ui` | no | The page where users look after their tokens, rendered with Inertia, and `laravel api-tokens:ui`. Without it the same routes answer JSON. |

# 1. Install

```sh
cargo add laravel-rust-api-tokens               # the core and JSON routes
cargo add laravel-rust-api-tokens --features ui  # with the page
```

With `ui`, `laravel api-tokens:ui` writes the page into `resources/js` once the provider is registered (see
[Migrate](#4-migrate) and [The page](#the-page)).

The page is built from your application's [shadcn/ui](https://ui.shadcn.com) components `badge`, `button`, `checkbox`,
`dialog`, `field`, `input`, `label` and `radio-group`. While one is missing, the command writes nothing and names the
ones to add. An application from `laravel new --rust` has no shadcn/ui yet; `init` sets it up first:

```sh
npx shadcn@latest init
npx shadcn@latest add badge button checkbox dialog field input label radio-group
```

# 2. Register the provider

Declare the abilities a token may get:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel::Application;
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider, text};

pub const READ_POSTS: Ability = Ability::new("posts:read", text!("Read posts")).preselected();
pub const WRITE_POSTS: Ability = Ability::new("posts:write", text!("Write posts"));

# fn main() {
Application::configure()
    .with_providers(|providers| {
        providers.add(
            ApiTokensServiceProvider::new::<User>()
                .abilities(Abilities::new([READ_POSTS, WRITE_POSTS])),
        );
    })
# ;
# }
```

Every token begins with `lrt`, as in `lrt_42_…`. Secret scanners look for that prefix, so give your application one of
its own that tells its tokens apart: `.prefix("blog")` makes them `blog_42_…`.

| Option | Default | What it does |
| --- | --- | --- |
| `prefix(..)` | `lrt` | How every token begins: 1 to 16 lowercase letters and digits. Changing it later ends no token. |
| `abilities(..)` | none | The abilities a token may get, each name once. A label is English text, `text!("…")`. |
| `lifetime_in_days(..)` | 90 | How long a token works unless its holder picks another lifetime. |
| `max_lifetime_in_days(..)` | 365 | How long a token may work at most. |
| `max_tokens_per_holder(..)` | 20 | How many working tokens a holder may have at once, also when several are issued at the same moment. |
| `max_lookups_at_once(..)` | 100 | How many tokens from one address are looked up at once; more at the same moment get 429, working ones too. |
| `accept_tokens_without_checksum()` | off | Only for moving over from tokens of your own, see [Moving over](#moving-over). |

A choice that makes no sense, such as a lifetime beyond the longest, stops the application when it boots.

# 3. Connect users

Implement `HasApiTokens` for your user model:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# impl User {
#     async fn has_permission(&self, _permission: &str) -> laravel::Result<bool> { Ok(true) }
# }
use laravel_rust_api_tokens::{Ability, HasApiTokens, USER};

impl HasApiTokens for User {
    type Key = u64;

    async fn find_token_holder(kind: &str, id: u64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }
        User::query().find(id).await
    }

    fn token_holder_id(&self) -> u64 {
        self.id
    }

    async fn may_use_tokens(&self) -> laravel::Result<bool> {
        Ok(self.is_active)
    }

    async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
        self.has_permission(ability.name()).await
    }
}
# fn main() {}
```

`Key` is the type of the user's id: `u64` in an application from `laravel new --rust`, `i64` where your models use it.
Tokens keep it as a signed 64-bit `holder_id`, so an id beyond `i64::MAX` can't hold a token.

Two answers are always yours, and a `User` without them doesn't compile: `may_use_tokens`, asked on every request, so a
deactivated account's tokens stop at once; and `may_grant`, whether the user may give a token an ability, such as when
they hold the permission it stands for. It is asked when a token is issued and again on every request the token makes,
once for each of its abilities: a token keeps only the abilities its holder may still give, so taking a permission away
takes it from the user's tokens at once. Keep it cheap, such as a lookup the request has already made; don't cache it
across requests, or a right taken away lives on until the cache forgets it. Both only let the tokens rest: once the
account is active again, or has the permission again, its tokens work as before, also one that leaked. Where switching
an account off should end them, call `revoke_tokens` in the same transaction, or set the moment `tokens_valid_since`
returns, below. When the answers come from one place, such
as the user's permissions, answer them together in `grantable`, which gets the abilities in question at once and
otherwise asks `may_grant` for each. A token always acts as its holder, with the holder's own rights.

Set `tokens_valid_since` too, for any holder whose credentials can change: tokens issued before the moment it returns
are refused on every request, such as all those from before the user's last new password. This is the security stamp of
ASP.NET Identity, and RFC 9700 §4.14.2 allows the same for OAuth's refresh tokens after a password change. It holds
however the tokens survived: an event listener that revokes them on a new password is a tidy-up, and misses whatever
happened while it wasn't running, such as in a build of the application without it. A token issued at that very moment,
such as right after the change in the same request, still works. The answer is `None` by default, which refuses no token
for its age, so set it:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# use laravel::time::Timestamp;
# use laravel_rust_api_tokens::USER;
# impl laravel_rust_api_tokens::HasApiTokens for User {
#     type Key = u64;
#     async fn find_token_holder(kind: &str, id: u64) -> laravel::Result<Option<Self>> {
#         if kind != USER { return Ok(None); }
#         User::query().find(id).await
#     }
#     fn token_holder_id(&self) -> u64 { self.id }
#     async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(self.is_active) }
#     async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) }
    async fn tokens_valid_since(&self) -> laravel::Result<Option<Timestamp>> {
        Ok(self.credentials_changed_at) // written by the application when the password changes
    }
# }
# fn main() {}
```

Keep that moment at least as precisely as the package keeps a token's `created_at`: cut to whole seconds, it falls
before the change, and a token issued earlier in the same second still works.

Read the clock only once you hold the holder's row: after the statement that writes the new password, or after a
`lock_for_update` of the row, or of every row where all accounts change at once. A change that reads it first and then
waits for a token being issued writes a moment before that token's `created_at`, and the token outlives the change:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel::db;
# use laravel::model::update;
# async fn credentials_changed(id: u64) -> laravel::Result<()> {
db::transaction(async |_| {
    let held = User::query().filter(User::id.eq(id)).lock_for_update().first().await?;
    if let Some(mut user) = held {
        update!(user { credentials_changed_at: Some(laravel::now().timestamp()) }).await?;
    }
    Ok(())
})
.await
# }
# fn main() {}
```

A token asked for at the very moment the password changes would come after that moment, and work: issuing reads the
holder when the request begins, and stores the token a moment later. So issuing holds the holder first in its
transaction, with `hold_token_holder`, and refuses the token with `HOLDER_CHANGED` under `name` when the holder
changed since the request read it: it is gone, `may_use_tokens` no longer holds, or `tokens_valid_since` is later.
By default `hold_token_holder` is `find_token_holder`, which locks nothing, so the check sees only a change committed
before it. Lock the row, so that a new password, which writes the same row, waits for a token being issued, and the
listener below then ends that token too:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# use laravel_rust_api_tokens::USER;
# impl laravel_rust_api_tokens::HasApiTokens for User {
#     type Key = u64;
#     async fn find_token_holder(kind: &str, id: u64) -> laravel::Result<Option<Self>> {
#         if kind != USER { return Ok(None); }
#         User::query().find(id).await
#     }
    async fn hold_token_holder(kind: &str, id: u64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }
        User::query().filter(User::id.eq(id)).lock_for_update().first().await
    }
#     fn token_holder_id(&self) -> u64 { self.id }
#     async fn may_use_tokens(&self) -> laravel::Result<bool> { Ok(self.is_active) }
#     async fn may_grant(&self, _: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> { Ok(true) }
# }
# fn main() {}
```

It is the first lock of the transaction that issues a token, before any other: changing the password, or switching the
account off, takes the same row first too, so neither waits for a lock the other holds. A change of your own that
issues a token, such as one that holds the account itself and then calls `create_token`, holds it first as well.

Another kind of holder, such as a service account, returns a `holder_kind` of its own; its routes take its tokens
through `ApiTokenGuard<ServiceAccount>`.

# 4. Migrate

```sh
laravel api-tokens:ui        # with `ui`: the pages, now that the provider is registered
laravel wayfinder:generate   # with `ui`: their props' types
laravel migrate
```

This creates `api_tokens`. The package's routes ask their [switch](#6-switch-it-on) on every request, which the
framework keeps in the `features` table; an application without it answers them with 500. If yours has none yet, add its
migration before migrating:

```rust,no_run
// database/migrations/2026_01_01_000000_create_features_table.rs
laravel::feature::table!();
# fn main() {}
```

# 5. What only your application knows

Which routes take tokens, and when tokens end. Put the guard in front of your API, and the package's routes under the
prefix of your settings. They bring `Authenticate` with them, so a guest is sent to your login page:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/posts.rs"));
# use laravel_rust_api_tokens::{Ability, text};
# pub const READ_POSTS: Ability = Ability::new("posts:read", text!("Read posts"));
# pub const WRITE_POSTS: Ability = Ability::new("posts:write", text!("Write posts"));
use laravel::auth::Authenticate;
use laravel_rust_api_tokens::{ApiTokenGuard, RequireAbilities};

# fn main() {
# laravel::Application::configure().with_routing(|routing, _| {
routing.api(|route| {
    route.middleware(Authenticate::via::<ApiTokenGuard<User>>()).group(|route| {
        route.get("/posts", posts::index).middleware(RequireAbilities::any([READ_POSTS, WRITE_POSTS]));
        route.post("/posts", posts::store).middleware(RequireAbilities::all([WRITE_POSTS]));
    });
});

routing.web(|route| {
    route.prefix("/settings").group(laravel_rust_api_tokens::routes);
});
# });
# }
```

A new password should end every token. The package doesn't know your password change, so listen for it. With
`laravel-rust-authentication`, listen for its `PasswordChanged`, which comes for exactly a new password, changed in the
profile or chosen through a link:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/authentication.rs"));
use laravel::event::{Event, listener};
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_authentication::events::PasswordChanged;

#[listener(at_dispatch)]
pub async fn revoke_tokens_after_a_new_password(event: Event<PasswordChanged>) -> laravel::Result<()> {
    if let Some(user) = User::query().find(event.user_id).await? {
        user.revoke_tokens().await?;
    }

    Ok(())
}
# fn main() {}
```

`at_dispatch` runs it in the transaction that changes the password, so both happen or neither does.

A password isn't the only way in that someone else may have used. `laravel-rust-authentication`
ends sessions, never tokens, also with `TwoFactorReset`, `SessionsEnded`, `IdentityUnlinked` and `PasskeyRemoved`;
decide for each whether the tokens go, too, with a listener like the one above. They should where the way in may have
been someone else's, as whoever came in by it may have issued a token that outlives the sessions. A passkey may also go
only because a device was replaced, and the person's scripts and agents would stop with it; if you end the tokens there,
say so beside the button.

Without that package, listen for the save of the password on your model in `src/app.rs`:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
use laravel::event::Event;
use laravel::model::Updated;
use laravel_rust_api_tokens::HasApiTokens;

# fn main() {
# laravel::Application::configure()
.with_events(|events, _| {
    events.listen(async |event: Event<Updated<User>>| {
        if event.changes.has(User::password) {
            event.model.revoke_tokens().await?;
        }
        Ok::<_, laravel::Error>(())
    });
})
# ;
# }
```

It hears every save through the model, `Auth::update_password` included, but not a password written by a query. Revoking
dispatches `TokensRevoked`, so `laravel-rust-oauth` ends the agents connected with those tokens too. Tokens keep their
holder's kind and key, not a foreign key, so where a holder is deleted, hold its row and call
`user.forget_token_holder()` in the same transaction: it revokes the tokens and dispatches `TokenHolderDeleted`, so
packages built on them, such as OAuth, remove what they keep for the holder. The package deletes tokens 24 hours after
they expired, every day at 03:17 UTC with `api-tokens:prune-expired`, which it schedules itself on one runner; set
`.keep_expired_for(3.days())` and `.prune_daily_at("02:30")` on the provider for others. `api-tokens:list` and
`api-tokens:revoke-all` know only holders that exist; revoke a deleted holder's token sooner with
`api-tokens:revoke <id>`.

For many holders at once there are two functions, each with one query however many holders and kinds. Each holder's kind
comes from its `holder_kind()`, never from a string, so the tokens of another kind with the same key stay untouched:

- `revoke_tokens_of(&holders)` revokes all their tokens and returns how many, such as for the accounts a clean-up
  deletes. Load them before you delete them, or have the `DELETE … RETURNING *` hand them back.
- `token_use_of(&holders)` tells, for each holder in their order, how many tokens it has (`count`, expired ones too) and
  when one was last used (`last_used_at`), such as for a page of service accounts.

Each holder is one value the query binds, and databases limit how many a query may bind (65 535 on PostgreSQL). Give
tens of thousands of holders in parts; more at once fail with the database's error and change nothing.

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
use laravel_rust_api_tokens::token_use_of;

# async fn list(accounts: Vec<User>) -> laravel::Result<()> {
let used = token_use_of(&accounts).await?;
for (account, used) in accounts.iter().zip(used) {
    // used.count, used.last_used_at
}
# Ok(())
# }
# fn main() {}
```

Whether a token may do everything, also what the application declares later, is `token.has_every_ability()`. Ask it
rather than looking for `*` among `abilities` yourself.

# 6. Switch it on

API tokens work while the feature flag `api_tokens` is on, which it is by default. Switch it off, and they are gone: the
routes answer 404, `menu()` lists nothing, and no token signs anyone in. The check still runs and turns every token away
with `401`, also those of MCP clients and agents signed in through OAuth; it never lets a request through unchecked. The
tokens stay, and work again once it is back on:

```rust,no_run
# async fn switch_off() -> laravel::Result<()> {
laravel::feature::deactivate(laravel_rust_api_tokens::management).await?;
# Ok(())
# }
```

`laravel feature:purge` without names deletes the stored value of every flag, this one's too. The flag is then back at
its default, so tokens that were switched off sign in again. To clean up in a deployment, run
`laravel feature:purge --except-defined`, which deletes only the flags the application no longer defines, or keep this
one with `--except api_tokens`.

`laravel_rust_api_tokens::menu().await?` lists the package's page for your menu, with its label key, link and flag, and
nothing while the package is off.

# The page

With the `ui` feature the page comes with the crate. Run `laravel api-tokens:ui` after installing and after every
update: it writes it to `resources/js/pages/vendor/api-tokens` and `resources/js/vendor/api-tokens`, replacing what an
earlier version wrote, and Vite builds it with your own pages. Check the files in.

The command replaces and removes only files that start with its line `// Generated by laravel-rust-api-tokens …`. A file
of your own where the page goes, or a symbolic link on the way, stops it before it writes anything, with a message
naming the path.

So that no update goes unnoticed, add a test:

```rust,no_run
# #[cfg(feature = "ui")]
# mod example {
#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_api_tokens::assert_ui_current("resources/js");
}
# }
# fn main() {}
```

The page imports shadcn/ui's components from `@/components/ui` and brings its own page header and form sections. Its
list is drawn by your application's table: render the page inside `ApiTokensUi` and hand it your table.

```tsx
import { ApiTokensUi } from '@/vendor/api-tokens/ui';

<ApiTokensUi DataTable={DataTable}>{page}</ApiTokensUi>
```

`DataTable` takes `ApiTokensTableProps` from the same file. The page also needs `react` 19 and `@inertiajs/react` 3.

The page reads the types of its props from `@/wayfinder/pages`, which
[laravel-rust-wayfinder](https://github.com/bastianhenneberg/laravel-rust-wayfinder) writes: register its
`WayfinderServiceProvider` and run `laravel wayfinder:generate` after `laravel api-tokens:ui`. A token issued before its
holder's credentials changed shows as expired, as the guard refuses it.

A new token is shown once, from `flash.api_token` (`name`, `plain_text_token`), until the user says they have it. After
a change the package flashes a toast, `flash.toast`, whose `message` is a key of its wording, such as
`api-tokens.created`; the wording of the toasts alone is in `@/vendor/api-tokens/toasts`, small enough to load with
every page.

# Using tokens

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel::auth::Authenticated;
# use laravel::http::NoContent;
# use laravel::prelude::*;
# pub const WRITE_POSTS: laravel_rust_api_tokens::Ability =
#     laravel_rust_api_tokens::Ability::new("posts:write", laravel_rust_api_tokens::text!("Write posts"));
# #[derive(serde::Serialize)]
# pub struct Post;
use laravel_rust_api_tokens::CurrentToken;

pub async fn index(user: Authenticated<User>, token: CurrentToken) -> laravel::Result<Json<Vec<Post>>> {
    if token.can(WRITE_POSTS) { /* ... */ }
    // ...
#     Ok(Json(Vec::new()))
}

pub async fn logout(token: CurrentToken) -> laravel::Result<NoContent> {
    token.revoke().await?;

    Ok(NoContent)
}
# fn main() {}
```

A route your own pages call as well takes a token or the session. Put it where it has one, such as in `routing.web`, and
chain `.or_session()`; `.optional()` lets a request without a token in as a guest:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/posts.rs"));
# use laravel::auth::Authenticate;
# use laravel_rust_api_tokens::ApiTokenGuard;
# fn main() {
# laravel::Application::configure().with_routing(|routing, _| {
routing.web(|route| {
    route.get("/posts", posts::index).middleware(Authenticate::via::<ApiTokenGuard<User>>().or_session());
});
# });
# }
```

There a guest is sent to the login page, as on every route with a session. Only a request without a token falls through:
one whose token is refused is answered as below, also when its session would let it in. `RequireAbilities` asks for a
token's abilities, so it refuses a request the session let in.

The framework's own checks count on these routes, too: they know the token's abilities by their names, as its scopes.
`RequireScopes::all(["posts:read"])` refuses a token without that ability, and `user.token_can("posts:read")`, such as
in a policy, answers `false` for it. Both let a request in that the session signed in. They hold behind
`ApiTokenGuard` only: where you call `authenticate` yourself, `token_can` knows of no token and answers `true`, so ask
the token it returns with `can`.

`CurrentToken` is the token the request came with; `current_token()` asks for it anywhere in the request. Its id is in
the request's context as `api_token_id`, so it reaches your logs and those of the jobs the request dispatches. The token
itself stays with the request: in a queued job `current_token()` is `None`, and nothing written into the context lets a
request in.

| The request | The answer |
| --- | --- |
| No token, on a route without a session | 401, `WWW-Authenticate: Bearer`, a browser too |
| A token that is misshapen, unknown, wrong, expired, revoked, or whose holder is gone or may not use tokens | 401, `WWW-Authenticate: Bearer error="invalid_token"` |
| A token in the URL (`?access_token=`, or `?token=` with one of the package's tokens), or more than one `Authorization` header | 400, `WWW-Authenticate: Bearer error="invalid_request"` |
| A token without an ability the route needs | 403, `WWW-Authenticate: Bearer error="insufficient_scope", scope="…"` |
| More than 30 failed tokens a minute from one address, or more tokens at once than `max_lookups_at_once` | 429, `Retry-After` |

The limit of 30 failed tokens a minute counts per address, as `request.ip_network()` gives it: an IPv6 address by its /64, as a
provider hands each client at least a whole /64 (RFC 4291, RFC 6177), so a guesser can't take a fresh address for every
30 guesses. Over the limit, every token gets `429` with `Retry-After` without being looked up, working ones too, and the
limit gives one attempt back every two seconds. Every failed token counts, also one looked up past the limit because it
arrived at the same moment as others: after a burst, an address stays locked as long as its failures call for, about two
seconds for each one over the limit. A token whose shape or checksum is wrong fails without being looked up and doesn't
count, so a client sending a broken token locks nobody out. Besides, at most 100 tokens from one address are looked up
at once: more at the same moment get `429` as well, working ones included. A working token gives its place back when its
lookup ends, also when its client goes away during it; only one that goes away in the very moment its place is being
taken leaves that place to come back over the minute, as a failed one does. So clients that send in parallel from one
address, such as agents behind a NAT, get in up to that number. A failed one keeps its place, and the places come back
over the minute, so guesses sent at once stop after about 100 lookups. Behind a load balancer or another proxy, tell the
framework which proxies to trust, or every client shares the proxy's address and 30 failed tokens from anyone lock out
everyone:

```rust,no_run
# fn main() {
# laravel::Application::configure()
.with_middleware(|middleware, _| {
    middleware.trust_proxies(["10.0.0.5"]); // only your own proxy's address
})
# ;
# }
```

Abilities are constants, so routes, checks and code that issues tokens name them by type: a misspelled ability doesn't
compile, and `Ability::new` refuses a name that isn't 1 to 64 lowercase letters, digits and `:`, `.`, `_` or `-` while
building. What arrives as text, from the form, a JSON client or the console, goes through `abilities_named` and must be
declared. A route needing an ability the provider isn't given fails with 500, naming the ability in the log (and, in
debug mode, on the error page) instead of locking the route for every token. A token gets the abilities its holder gives
it, or every ability with `every_ability()` (stored as `*`), which only a holder who may give every declared ability may
give. A request's token has only the abilities its holder may still give: `token.can`, `RequireAbilities`,
`CurrentToken` and `current_token()` see those, while `tokens()` and the page show what was given. A token with every
ability keeps `*` while its holder may give every declared ability, and stands for those they still may otherwise. Its
use is noted in `last_used_at` at most once a minute, so reading a token costs one query for the token, one for its
holder, taking a place among the lookups at once in the cache and giving it back, and what `grantable` asks for its
abilities. The token is read from the database that writes, never from a replica, so a revoked one is refused at once;
where its use can't be noted, the failure is reported and the token works.

## Tokens for one resource

An authorization server, such as [laravel-rust-oauth](https://github.com/bastianhenneberg/laravel-rust-oauth), issues
tokens that work for one resource only, such as an MCP endpoint (RFC 8707), and for an hour:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel_rust_api_tokens::HasApiTokens;
# pub const READ_POSTS: laravel_rust_api_tokens::Ability =
#     laravel_rust_api_tokens::Ability::new("posts:read", laravel_rust_api_tokens::text!("Read posts"));
# async fn issue(user: User) -> laravel::Result<()> {
let issued = user.create_token("Claude Code").abilities([READ_POSTS])
    .for_resource("https://example.com/mcp")
    .expires_in_minutes(60)
    .await?;
# Ok(())
# }
# async fn resource(request: laravel::http::Request) -> laravel::Result<()> {

// in the route that is that resource
match laravel_rust_api_tokens::authenticate_for::<User>(&request, "https://example.com/mcp").await? {
    Ok(authentication) => { /* authentication.holder, authentication.token */ }
    Err(rejection) => return Err(rejection.into_error()), // 401 or 400 with WWW-Authenticate
}
# Ok(())
# }
# fn main() {}
```

Only `authenticate_for` with the same resource lets such a token in; the guard and `authenticate` refuse it, so it opens
no other route. It doesn't count toward `max_tokens_per_holder`: its issuer keeps limits of its own. A token without a
resource, every token issued before 0.3 included, works as it always did, on every route its abilities allow. `resource`
on `ApiToken`, `TokenIssued` and `RevokedToken` tells the two apart.

# Moving over

An application that issued tokens of its own, `<prefix>_<id>_<secret>` with a SHA-256 hash of the secret, moves them
into `api_tokens` with `issued_without_checksum` set to true, and switches on `accept_tokens_without_checksum()`: their
tokens keep working, and new ones get the checksum. Only the marked rows may come without a checksum; a token the
package issued, cut short of its checksum, is refused and counts as a failed token. This is a help for moving over, not
a second format: a new application leaves it off. Every moved token needs an expiry; give tokens that had none one, such
as a year from the move, and tell their holders.

# Events

Issuing a token dispatches `laravel_rust_api_tokens::events::TokenIssued` with its holder, key, name, abilities and
expiry, and revoking dispatches `TokensRevoked` with the holder and the key and name of each token, one for each holder
that had any: from the page, the console, `ApiToken::revoke`, `revoke_tokens`, `revoke_tokens_of` and
`revoke_tokens_held_by` alike. Neither carries the secret or its hash. Both come inside the transaction that issues or
deletes the tokens: listen with `#[listener(at_dispatch)]` to act in it, such as to write an audit log entry that stays
or goes with the change. They don't say who acted: the listener runs in the request, command or job that did, and reads
that from there. `prune_expired` deletes tokens that ran out, which revokes nothing, and dispatches no event.
`ApiToken::revoke` deletes its token as a model, so a listener of `laravel::model::Deleted<ApiToken>` hears of it too;
the ways that revoke several tokens delete them by query and tell them only through `TokensRevoked`.
`forget_token_holder` dispatches `TokenHolderDeleted` with the holder's kind and key after its `TokensRevoked`, also for
a holder that had no tokens, so what is built on tokens and outlives them goes with the holder.

`IssuingLimitReached` names the holder whose tries to issue a token, password and all, are used up: 20 at once, after
which the hour gives one back every three minutes. Someone with their session may be guessing their password. It comes
once an hour at most, however often a try that came back is used up again; a listener tells the user, such as by mail,
and may name the session's address from its request. The tries count by account before the password is checked, on
purpose: guesses from many addresses still stop at 20 an hour in the long run. The price is that whoever holds a
session of the account can keep the user from issuing a token, for as long as they use up each try that comes back;
the session itself, and everything else, keeps working.

# Building on tokens

A package or application that keeps something per token holder names the holder with `Holder`: its kind and its key
as tokens store them, written `user:5`. `Holder::of(&user)` takes it from any `HasApiTokens`, `token.holder()` from a
token, `"user:5".parse()` reads it back, and it serializes and deserializes as that text, such as in a session.
`holder.find::<User>()` looks the holder up again, and only finds one that says it is of that kind with that key.
`revoke_tokens_held_by(&holder)` revokes its tokens. The MCP access, OAuth and audit packages take this one type, so a
holder means
the same in each. A secret of its own, such as a code, is stored as `SecretHash::of(&secret)`, a column type like
`ApiToken`'s, and checked with `matches`, which takes as long however much of a guess was right.

# The routes

| Method | Path | With `ui` | As JSON |
| --- | --- | --- | --- |
| GET | `/api-tokens` | the page | the user's tokens, newest first |
| POST | `/api-tokens` | back to the page | 201 with the token and `plain_text_token`, `Cache-Control: no-store` |
| DELETE | `/api-tokens/{api_token}` | back to the page | 204 |
| DELETE | `/api-tokens` | back to the page | 204, every token of the user revoked |

`POST` takes `name`, `abilities`, `expires_in_days` and `current_password`, at most 6 times a minute for each account
and, over the hour, 20 times at once and then once every three minutes. A try beyond that fails under `name` with
`ISSUING_THROTTLED`, which says how many seconds to wait: the page shows it next to the name, and a JSON client gets it
with 429 and `Retry-After`. A client that asks for JSON (`Accept: application/json`) always gets JSON. Errors come as
422 with the messages by field: `TOO_MANY_TOKENS`, `UNKNOWN_ABILITY`, `ABILITY_NOT_GRANTABLE` and
`LIFETIME_OUT_OF_RANGE`. Another user's token answers 404.

# Console

| Command | What it does |
| --- | --- |
| `laravel api-tokens:issue <holder> <name> [--ability …] [--days …] [--kind …]` | Issues a token and shows it once. |
| `laravel api-tokens:list <holder> [--kind …]` | Lists a holder's tokens. |
| `laravel api-tokens:revoke <id>` | Revokes a token. |
| `laravel api-tokens:revoke-all <holder> [--kind …]` | Revokes every token of a holder. |
| `laravel api-tokens:prune-expired [--hours 24]` | Deletes tokens that expired longer ago than the provider keeps them, or than `--hours`; scheduled daily by the package. |
| `laravel api-tokens:ui` | Writes the page into `resources/js` (with `ui`). |

The console acts as the operator, who may give any declared ability, such as for a deployment's token.

# Without Inertia

Leave the `ui` feature off: the same routes answer JSON for a client of your own (see [The routes](#the-routes)), and
the Rust functions serve pages of your own. Three handlers with plain HTML views,
`resources/views/api_tokens/index.html` and `created.html`:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
use laravel::auth::Auth;
use laravel::http::header::CACHE_CONTROL;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel::view::{View, data, view};
use laravel_rust_api_tokens::tokens::TokenForm;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};

pub async fn index(auth: Auth<User>) -> laravel::Result<View> {
    let me = auth.user().await?.or_abort(401)?;
    let tokens = me.tokens().await?;

    Ok(view("api_tokens.index", data! { tokens }))
}

// `TokenForm` asks for the user's password, as the package's own route does.
pub async fn store(auth: Auth<User>, input: ValidRequest<TokenForm>) -> laravel::Result<Response> {
    let me = auth.user().await?.or_abort(401)?;
    let (form, _) = input.into_parts();
    let mut pending = me.create_token(form.name).abilities_named(form.abilities.unwrap_or_default());
    if let Some(days) = form.expires_in_days {
        pending = pending.expires_in_days(days);
    }
    let issued = pending.await?;

    // The only time the whole token is shown, so no cache may keep the page.
    Ok(view("api_tokens.created", data! { plain_text_token => issued.plain_text_token.expose() })
        .into_response()
        .with_header(CACHE_CONTROL, "no-store"))
}

pub async fn destroy(auth: Auth<User>, api_token: ApiToken) -> laravel::Result<Redirect> {
    let me = auth.user().await?.or_abort(401)?;
    laravel::abort_unless(api_token.is_held_by(&me), 404)?;
    api_token.revoke().await?;

    Ok(Redirect::to("/settings/api-tokens"))
}
# fn main() {}
```

A route that binds `ApiToken` names its parameter `{api_token}`. `me.revoke_tokens()` revokes all of them at once.

Put `IssuingLimit` in front of the route that issues, as the package does on its own: it counts each try before the
password is checked, with the limits of `POST /api-tokens`, so guesses that arrive together can't all slip through.

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# mod api_tokens {
#     pub async fn store() -> &'static str { "" }
# }
use laravel_rust_api_tokens::IssuingLimit;

# fn main() {
# laravel::Application::configure().with_routing(|routing, _| {
#     routing.web(|route| {
route.post("/settings/api-tokens", api_tokens::store).middleware(IssuingLimit);
#     });
# });
# }
```

Every try counts, also one that fails at the password or at the input, such as a name that is too long. A token issued
in a request without it, such as through laravel-rust-mcp-access, counts the same way when it is issued, each token on
its own: a request that issues seven at once for one holder gets the seventh refused. A request that `IssuingLimit`
counted issues as many as it likes. Issuing outside a request, in a job, a seeder, a console command or a test without a
request, counts nothing, and neither does a token for a resource, whose issuer keeps its own limits.

The tries count for the token's holder, not for whoever issues it. Whoever issues tokens for someone else, such as
administrators for a service account, shares that holder's tries: six in a minute by one administrator keep the others
from issuing for that account until the minute has passed.

Beyond the limits, nothing of yours is needed: a form goes back with `ISSUING_THROTTLED` under `name`, which says how
many seconds to wait ("1 second" with `ISSUING_THROTTLED_ONE_SECOND`), translated like the package's other messages, and
a JSON client gets the same message with `429` and `Retry-After`. A form of yours shows it where it shows the errors of
the token's name.

# Testing

`acting_as` signs a user in without a token, so the guard lets the request through, but `CurrentToken` and
`RequireAbilities` find no token and answer 401. Test token routes with a real token:

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel::testing::prelude::*;
# use laravel_rust_api_tokens::HasApiTokens;
# pub const READ_POSTS: laravel_rust_api_tokens::Ability =
#     laravel_rust_api_tokens::Ability::new("posts:read", laravel_rust_api_tokens::text!("Read posts"));
# async fn posts_need_a_token(app: Application, user: User) -> laravel::Result<()> {
let token = user.create_token("test").abilities([READ_POSTS]).await?.plain_text_token.expose().to_owned();

app.get("/api/posts").token(&token).await.assert_ok();
# Ok(())
# }
# fn main() {}
```

# Translations

The package's messages are English sentences and come with a German translation, which the framework uses while the
current language is German: `APP_LOCALE=de`, or `lang::set_locale("de")` for a request. For another language, or your own
wording, add the English text to your application's `lang/<locale>.json`; your file wins over the package's:

```json
{
    "The token may not do this.": "Dieses Token hat dafür nicht genug Rechte."
}
```

[`lang/de.json`](https://github.com/bastianhenneberg/laravel-rust-api-tokens/blob/main/lang/de.json) lists every text
there is to translate.

# Updating

After `cargo update`, run `laravel api-tokens:ui` with `ui`, so the page in `resources/js` matches the new version;
`assert_ui_current` fails until you do. A new minor version can change what your code uses: the
[CHANGELOG](https://github.com/bastianhenneberg/laravel-rust-api-tokens/blob/main/CHANGELOG.md) says under **Upgrading**
what to do.

# Limitations

- **No cookies.** Tokens are for programs and devices; a single-page application of your own signs in with the session,
  which a route takes besides tokens with [`.or_session()`](#5-what-only-your-application-knows).
- **One holder type per guard.** A route takes the tokens of one kind of holder.
- **The limit on a holder's tokens holds per database.** Tokens are counted and stored in one transaction, under an
  advisory lock for the holder on PostgreSQL and a lock on the holder's tokens and the gap after them on MySQL and
  MariaDB; SQLite writes one transaction at a time, and issuing at the same moment may fail there with a database error
  instead of waiting. On MySQL and MariaDB that gap lock needs the default isolation level, `REPEATABLE READ`; on
  PostgreSQL the advisory lock needs its default, `READ COMMITTED`: under `REPEATABLE READ` the count reads from before
  the lock and more tokens than the limit get through, under `SERIALIZABLE` the limit holds but issuing at the same
  moment fails with a server error.
- **Bound to the framework's rate limiter.** The limit on lookups at once takes and gives back places with `Bucket` from
  `laravel-rust-cache`, which the framework brings but doesn't re-export. The package asks for the same version as
  `laravel-rust`, so it is the framework's own copy, counting in the application's default cache store, and checks it
  with every framework release. Failed tokens count with `laravel::rate_limit`, which allows its 30 attempts at once and
  then gives one back every two seconds. With the database cache store, tokens arriving at once from one address cost
  some 50 cache queries each, and up to some 200 when hundreds arrive together, as the places they take and give back
  keep changing under each other; a token whose place or failure can't be counted for that reason gets `429` with
  `Retry-After: 1`.
- **Revoking stops the next request, not one already let in.** `revoke` deletes the token's row; a request whose guard
  read it a moment before goes on to its end, as it would have a moment earlier. Every request after the revocation is
  refused (the tests check it with `/logout`). Closing that moment would cost a write on every request, where the
  package notes a token's use at most once a minute.
- **The switch holds `true` or `false`.** The framework counts any other value stored for `api_tokens` in the `features`
  table as on, and replaces one that isn't JSON with the default, on. Change the switch only through the package or
  `laravel::feature`, never by hand in the table.
