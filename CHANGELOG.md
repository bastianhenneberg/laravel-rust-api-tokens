# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows
[Semantic Versioning](https://semver.org/).

## 0.11.2 – 2027-01-02

A token's long name no longer covers the new token, and the docs say what switching an account off does to its tokens.

### Upgrading

With `ui`, run `laravel api-tokens:ui`, as after every update. No table changes.

Look at what your application does when it switches an account off. `may_use_tokens` only lets the tokens rest: once the
account is switched on again, those not expired work as before. Where they should be gone, call `revoke_tokens` in the
transaction that switches the account off, or set the moment `tokens_valid_since` returns.

### Fixed

- The docs of `may_use_tokens` and the guide say so. They read as if the tokens were gone for good.
- A long title, or a token's long name without a space, breaks instead of running off a phone. The name cut off the new
  token, which is shown only once, covered it on a wide screen, and ran out of the question before revoking.
- The changelog dates 0.11.1 to the day it was released.

## 0.11.1 – 2026-12-30

A token asked for at the moment its holder's password changes, or the holder is switched off, no longer outlives the
change.

### Upgrading

Implement `hold_token_holder` on every holder whose credentials can change, with its row locked; it is otherwise the
same lookup as `find_token_holder`:

```rust
async fn hold_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
    if kind != laravel_rust_api_tokens::USER {
        return Ok(None);
    }
    User::query().filter(User::id.eq(id)).lock_for_update().first().await
}
```

Without it the package locks nothing, and a change committed while the token is stored is still missed. Where your
application issues a token in a transaction of its own that already holds the account, the account's row must be the
first lock there too.

Look at whatever writes the moment `tokens_valid_since` returns: it must read the clock only once it holds the
account's row, after the statement that writes the password or a `lock_for_update`. A moment read before waiting for a
token being issued comes before that token, which then outlives the change. Where a holder is deleted, hold its row
before `forget_token_holder()`.

### Security

- Issuing a token read its holder when the request began and stored the token a moment later, after a new password
  committed in between: its `created_at` came after `tokens_valid_since`, so the token worked, and the listener that
  revokes tokens on a new password had already run. The same held for a holder switched off in between, whose token
  came back to life when the holder was switched on again. Issuing now holds the holder first in its transaction, with
  the new `HasApiTokens::hold_token_holder`, and refuses the token under `name` with the new `HOLDER_CHANGED` when
  the holder changed since the request read it: it is gone, may no longer use tokens, or `tokens_valid_since` is
  later. With the row locked, a new password that comes during issuing waits for it and then ends the token as well.

### Added

- `HasApiTokens::hold_token_holder`, by default `find_token_holder`, and `Holder::hold`, its counterpart of
  `Holder::find`, for packages that issue tokens for a holder they know by kind and key.
- `HOLDER_CHANGED`, in English and German.

## 0.11.0 – 2026-12-27

The package runs on `laravel-rust` 0.7, and the framework's own checks of a token's scopes hold for these tokens.

### Upgrading

This release requires `laravel-rust` 0.7. Upgrade the application to it first, as its `docs/upgrade.md` describes for
0.6 and 0.7, and raise this dependency to `0.11` in the same step, with `laravel-rust-oauth` at 0.13 and
`laravel-rust-mcp-access` at 0.16 if you use them: an application on `laravel-rust` 0.7 can't use a package built for
0.5. With `ui`, run `laravel api-tokens:ui`, then `laravel wayfinder:generate`, as after every update.

- No table and no route parameter of this package has another name: the framework's new rules for plurals and
  singulars (its 0.6) don't touch them. Look at your own models and resource routes, as its `docs/upgrade.md` says.
- The tokens, their table and their hashes stay as they are: every token issued before works on.

### Added

- `RequireScopes` and `user.token_can(…)`, which `laravel-rust` 0.6 brought, know what a token may do behind
  `ApiTokenGuard`: they get its abilities, as far as the holder may still give them. A guard that says nothing counts
  for the framework as a token that may do everything. `RequireAbilities` and `current_token()` work as before. Where
  you call `authenticate` yourself, `token_can` knows of no token: ask the token it returns with `can`.

### Fixed

- A token is read from the database that writes. With read replicas (`DB_READ_HOSTS`), a token that was just revoked
  could work until the replica had caught up.
- When the use of a token can't be noted (`last_used_at`), the failure is reported and the request goes on, instead of
  failing with a server error.

### Changed

- The wait over the limit on issuing tokens is rounded up from the first nanosecond, as the framework's `Retry-After`.
- The checksum comes from `crc32fast`, which the framework brings already, in place of `crc`. It is the same checksum.
- `Text`, `PlainSecret` and `MenuItem` are those of `laravel-rust-support` 0.3.

## 0.10.0 – 2026-12-25

The label of an ability is a `Text`, which only `text!("…")` makes: a key by name such as `api-tokens.posts.read`
doesn't compile, nor does a plain string.

### Upgrading

Raise this dependency to `0.10`. With `ui`, run `laravel api-tokens:ui`, then `laravel wayfinder:generate`, as after
every update. Wrap each label in `text!`, which the crate re-exports:

```rust,ignore
// Before
use laravel_rust_api_tokens::Ability;

pub const READ_POSTS: Ability = Ability::new("posts:read", "Read posts").preselected();

// After
use laravel_rust_api_tokens::{Ability, text};

pub const READ_POSTS: Ability = Ability::new("posts:read", text!("Read posts")).preselected();
```

A label that was a key of a translation becomes its English text; move the translation in your `lang/<locale>.json`
from the key to that text. Where you read a label, `label()` is a `Text` now: `lang::get!(ability.label().english())`
says it in the request's language. The names stored with the tokens stay the same. An application that uses
`laravel-rust-oauth` or `laravel-rust-mcp-access` raises them in the same step, to the versions on this one.

### Changed

- `Ability::new(name, label)` takes the label as a `Text`, and `label()` returns it. It stays `const`. The crate
  re-exports `Text` and `text!` from `laravel-rust-support` 0.2.1. The token page gets the label as the same string as
  before.

## 0.9.0 – 2026-12-24

A route can take a token or the session, revoking says whether it did, and the package's messages come with their German
translation.

### Upgrading

Raise this dependency to `0.9`. With `ui`, run `laravel api-tokens:ui`, then `laravel wayfinder:generate`, as after
every update. An application that uses `laravel-rust-oauth` raises it to 0.11 in the same step, and
`laravel-rust-mcp-access` to 0.13.

An application that collects the menu entries of several of this author's packages in one list raises them in the same
step: `MenuItem` is one type only where they use the same `laravel-rust-support`, here 0.2.

1. `ApiTokenGuard` finds nobody in a request without a token instead of failing. A route with the guard alone answers as
   before, `401` with `WWW-Authenticate: Bearer`; a browser reads a line of plain text there instead of the error page.
   Without a token the message is the framework's own, in English, as for every guest.
2. Look at routes that name the guard with `.or_session()`, `.or::<…>()` or `.optional()`: what comes after it now has
   its turn, where a request without a token ended with `401`. A token that is misshapen, wrong, expired, in the URL or
   sent twice still ends the request and never falls back to the session. On a route with `.or_session()` a browser
   without either is sent to the login page; API clients send `Accept: application/json`.
3. Code that calls `ApiTokenGuard::user` itself gets `Ok(None)` for a request without a token.
4. `ApiToken::revoke` and `CurrentToken::revoke` return `laravel::Result<bool>`: `false` when the token was gone
   already. A function that ended in `token.revoke().await` and returned `laravel::Result<()>` ends in
   `token.revoke().await?; Ok(())`.
5. `MESSAGES` is gone. Delete the translations under `validation.api_tokens_…`: German comes with the package. For
   another language or your own wording, add the English text to your `lang/<locale>.json`, which wins over the
   package's. The language is the framework's, `APP_LOCALE` or `lang::set_locale`, which laravel-rust-localization sets
   from 0.8.1 on.

### Added

- `Authenticate::via::<ApiTokenGuard<User>>().or_session()`: a route for the application's own pages and for tokens. The
  guide shows it.
- The German translation of every message, `lang/de.json`, looked up by the framework.

### Changed

- `MenuItem` and `PlainSecret` are from `laravel-rust-support` 0.2, as in this author's other packages from now on.
- `ApiToken::revoke` and `CurrentToken::revoke` say whether this call revoked the token. A log of revocations asks that
  in the same transaction, so two at once leave one entry.
- Failed tokens count by the framework's `request.ip_network()`, the same networks as before.

### Fixed

- The pages find an application's own wording, and the labels of its abilities that are keys of a translation, with
  `laravel-rust-localization` 0.9 too, which shares every text by its whole key instead of by groups. Earlier versions
  work as before.

### Removed

- `MESSAGES`, the names to translate the messages under.

### Documentation

- The example that deletes a holder with `forget_token_holder` tries its transaction again when the database ends it for
  a conflict with a request of that holder.
- The READMEs name what the framework's own tokens, merged but not released yet, will bring.

## 0.8.0 – 2026-12-23

The package runs on `laravel-rust` 0.5, with `laravel-rust-wayfinder` 0.5 for its pages.

### Upgrading

This release requires laravel-rust 0.5. Upgrade the application to laravel-rust 0.5 first, as its `docs/upgrade.md`
describes, and raise this dependency to `0.8` in the same step: an application on laravel-rust 0.5 can't use a package
built for 0.4. With `ui`, raise `laravel-rust-wayfinder` to 0.5 as well and run `laravel api-tokens:ui`. Nothing else
changes in the application.

### Changed

- `api-tokens:prune-expired` deletes the tokens itself again instead of in a task it started for that. laravel-rust
  0.5 keeps large futures off the stack in debug builds, so a scheduled run no longer overflows it.

## 0.7.4 – 2026-12-21

### Documentation

- The examples keep the default prefix `lrt`, which matches the `lrt_42_…` they show; the quick start set `blog` and
  the provider's example `cm`. A sentence next to them says that secret scanners look for the prefix and how
  `.prefix(..)` sets one that tells an application's tokens apart.

## 0.7.3 – 2026-12-18

### Documentation

- The README is short: what the package does, a quick start, what to do when Laravel for Rust ships its own tokens and
  its status, with a note at the top that this is a community package, not made by Laravel. The reference moved to the
  guide on docs.rs (`docs/guide.md`, the crate documentation), whose examples compile as doctests; the German messages
  are listed there.
- The crate metadata links the documentation and says it is a community package.
- The quick start first names what the package needs, with Laravel for Rust 0.4 and Rust 1.99, and its steps run in
  the order shown.

## 0.7.2 – 2026-12-17

### Security

- The parts of a token a request presents print without its secret in their debug output, as `SecretHash` already
  does, so a debug line written while the guard reads a token can't carry it into a log.

## 0.7.1 – 2026-12-17

### Fixed

- `api-tokens:prune-expired` gets through when the scheduler runs it in a debug build of laravel-rust 0.4. The
  scheduler's own frames take most of the 2 MiB of a worker or test thread there, and with the pruning on top of them an
  application with more scheduled work could overflow it. The pruning now runs in a task of its own, which starts at the
  foot of the stack, with the command's context and tracing span, and the command waits for it. Release builds and the
  main thread were not affected.

## 0.7.0 – 2026-12-17

The package runs on `laravel-rust` 0.4, which closes several request and WebSocket memory amplification paths, and
every example in its documentation compiles.

### Upgrading

1. This release requires laravel-rust 0.4. Upgrade the application to laravel-rust 0.4 first and raise this
   dependency to `0.7` in the same step: an application on laravel-rust 0.4 can't use a package built for 0.3. With
   `ui`, raise `laravel-rust-wayfinder` to 0.4 as well and run `laravel api-tokens:ui`.
2. `ApiTokenGuard` implements the framework's `RequestGuard`, whose `user` takes `&mut Request` since laravel-rust
   0.4. Routes behind `Authenticate::via::<ApiTokenGuard<User>>()` change nothing; code that calls
   `ApiTokenGuard::user` itself passes `&mut request`.

### Changed

- Requires `laravel-rust` 0.4, and with `ui` `laravel-rust-wayfinder` 0.4.
- `forget_token_holder`, `revoke_tokens`, `revoke_tokens_of` and `revoke_tokens_held_by` box their transaction, so
  the future an application awaits stays small, and clippy's `large_futures` doesn't ask the application to box it.

### Documentation

- The examples in the API documentation compile as doctests instead of being `ignore`d, with what they need around
  them in hidden lines.
- The README's examples compile as doctests instead of being `ignore`d: `docs/readme-examples.md` has each one with
  what it needs around it, and `tests/readme.rs` keeps both READMEs showing the same code. The crate ships the file,
  so its doctests compile from the published crate too.

## 0.6.3 – 2026-12-14

A try to issue a token beyond the limits tells the user how long to wait, in a form as in JSON.

### Upgrading

1. Translate the two new messages, `api_tokens_issuing_throttled` and `api_tokens_issuing_throttled_one_second`, under
   `validation.<name>`, keeping `:seconds` (the guide has the German ones). Untranslated, they come in English.
2. A JSON client beyond the limits still gets `429` with `Retry-After`, now with the message and `errors.name` in the
   body instead of "Too Many Attempts.", and without the `X-RateLimit-*` headers. A browser form gets `422` and goes
   back with the message under `name`, where it got an error page with `429` before.

### Fixed

- A form that issues a token beyond the limits, the package's page as well as the application's own forms, goes back
  with `ISSUING_THROTTLED` under `name`, which says how many seconds to wait, instead of a blank `429` page. A JSON
  client gets the same message with `429` and `Retry-After`. The application writes no code for it; `anyhow`, which
  the framework's errors are built on, marks the refusal for the JSON answer.
- What tells the issuing that `IssuingLimit` counted the request is a value only the package reaches. Code of the
  application or another package could set or remove the hidden context value it was before, and it went along into
  every job dispatched from the request.
- The documentation says that every try counts, also one that fails at the password or the input; that a request
  without `IssuingLimit` counts each token it issues; and that the tries count for the token's holder, so whoever
  issues for someone else shares that holder's tries.

## 0.6.2 – 2026-12-13

Issuing a token in a request keeps to the limits of `POST /api-tokens`, also on the application's own routes.

### Upgrading

1. An application that issues tokens on routes of its own now gets `429` beyond 6 a minute and 20 an hour for each
   holder, as the package's route does; before, these routes had no limit (OWASP API4:2023, Unrestricted Resource
   Consumption). Issuing outside a request, in jobs, seeders, console commands and tests without a request, counts
   nothing, as do tokens for a resource.
2. A route of your own that issues a token with the user's password puts `IssuingLimit` in front of it, so guesses
   count before the password is checked.

### Added

- `IssuingLimit`, the middleware of `POST /api-tokens`, for the application's own routes that issue tokens.

### Fixed

- Issuing a token in a request counts toward the limits wherever it happens, such as through laravel-rust-mcp-access,
  not only on the package's route. A request that `IssuingLimit` counted counts once.

## 0.6.1 – 2026-12-13

### Upgrading

1. With `ui`, run `laravel api-tokens:ui` after raising the version: the page's translation changed, and
   `assert_ui_current` fails until the application's copy is the new one.

### Fixed

- The page takes English for a language it has no texts in, whatever the locale is called. A locale named like a
  property every JavaScript object has, such as `constructor`, broke the page.

## 0.6.0 – 2026-12-13

The plain token, the menu item and the messages come from laravel-rust-support, a holder can be looked up and kept in
a session, the page's props are typed in Rust, and issuing a token has a ceiling for each account.

### Upgrading

1. Raise this dependency to `0.6`. Packages built on it raise with it: laravel-rust-mcp-access 0.9 and
   laravel-rust-oauth 0.6.
2. `PlainTextToken` is gone: `NewAccessToken::plain_text_token` is a `laravel_rust_api_tokens::PlainSecret` (the one of
   laravel-rust-support), with the same `expose()`. Its debug output, and `SecretHash`'s, says `[removed]` instead of
   `[redacted]`.
3. `current_token()` returns the `Option<ApiToken>` itself, as it can't fail: drop the `?`.
4. `revoke_tokens_held_by` takes a `&Holder`: `revoke_tokens_held_by(&Holder::new(kind, id))`.
5. `MenuItem` is laravel-rust-support's, re-exported here: it has the same fields, but is made with `MenuItem::new`.
6. Translate the messages under `validation.<name>`, by the names in `MESSAGES` such as `api_tokens_too_many_tokens`,
   no longer by their English text (the guide on docs.rs, Translations).
7. With `ui`, the application needs laravel-rust-wayfinder 0.3 with its `WayfinderServiceProvider`: the page imports
   its props from `@/wayfinder/pages`. Run `laravel api-tokens:ui`, then `laravel wayfinder:generate`.
8. `POST /api-tokens` allows each account 20 tries at once over the hour, then one every three minutes, besides the 6
   a minute; listen to `events::IssuingLimitReached` to tell the user.

### Added

- `Holder::find::<H>()` looks a holder up again, only one that says it is of that kind with that key; the guard and
  the console go through it. `ApiToken::holder()` names a token's holder. `Holder` deserializes from `<kind>:<id>`,
  with the checks of `parse`.
- `events::IssuingLimitReached`, dispatched once an hour at most when a holder has used up their tries to issue a
  token, for the application to tell them.
- The feature `typescript`: the TypeScript of the page's types through ts-rs, `ApiTokenRow`, `ApiTokenAbilityLabel`
  and `ApiTokenAbility`. `ui` brings it.

### Changed

- `POST /api-tokens` counts each try by account before the password is checked: 6 a minute, as before, and now over
  the hour 20 at once, then one every three minutes, from whatever address, where before only the minute was limited.
  Whoever holds a session of the account can keep the user from issuing a token, for as long as they use up each try
  that comes back: the price of stopping guesses from many addresses, which only a count by account does.
- The token page shows a token issued before its holder's credentials changed as expired, as the guard refuses it.
- The page's props are a struct deriving laravel-rust-wayfinder's `Page`, and the page reads them from what
  `wayfinder:generate` writes instead of declaring them itself. The props sent are the same.
- A token's secret is drawn with laravel-rust-support's `random_token`: a system without randomness fails the request
  with an error instead of panicking.
- A misshapen choice on the provider, such as a prefix with capitals, stops the boot with an error whose text only the
  log and the console show. A client of a router that boots at its first request got the text as the message of its
  `500` even without debug mode; it gets `Server Error` now.
- `PlainSecret`, `MenuItem` and the messages macro come from laravel-rust-support, where the other packages take
  them from too.
- The page's dialog that asks before revoking is an `alertdialog` for assistive technology, and on a low window its
  fields scroll while its buttons stay in sight. The language of a locale such as `pt_BR` is found, and a placeholder
  such as `:count` no longer replaces the start of `:counter`.

### Documentation

- The README asks to keep the moment `tokens_valid_since` returns at least as precisely as a token's `created_at`:
  cut to whole seconds, it lets through a token issued earlier in the same second.
- The README points to the Upgrading notes here.
- The entry of 0.5.2 has the words it was published with again.

## 0.5.2 – 2026-12-11

### Fixed

- A token ends at the moment its `expires_at` comes, as a JWT's `exp` does (RFC 7519 §4.1.4): the guard refuses it
  and `ApiToken::is_expired` says so from that second on. Until now it still worked in that very moment, while the
  limit of working tokens no longer counted it.

## 0.5.1 – 2026-12-11

### Added

- `HasApiTokens::tokens_valid_since`: the moment before which a holder's tokens no longer work, such as its last new
  password. The guard refuses an older token on every request, however it survived the change. `None` by default,
  which changes nothing until the application sets it; packages built on tokens, such as OAuth, can ask it too.

## 0.5.0 – 2026-12-09

The package runs on laravel-rust 0.3, whose own database drivers replace sqlx.

### Upgrading

1. Upgrade the application to laravel-rust 0.3 first, as its `docs/upgrade.md` describes, and raise this dependency
   to `0.5` in the same step: the earlier releases of this package need laravel-rust 0.2.
2. Nothing else changes in how you use the package. Its migrations take the framework's renamed `Transaction` and run
   unchanged, under the names they had, so `laravel migrate` runs none of them again.
3. If your own route takes the package's form, rename `tokens::NewToken` to `tokens::TokenForm`: the MCP access
   package has a `NewToken` of its own, which means something else.

### Added

- `Holder` (`<kind>:<id>`, `Holder::of`, `FromStr`, serialized as text) and `InvalidHolder`, the one name for a token
  holder that the packages built on tokens share. It moves here from the MCP access package, unchanged.
- `SecretHash` is exported, with `SecretHash::of` and `matches`, for a package that stores secrets of its own, such as
  the OAuth package's codes.

### Changed

- `tokens::NewToken` is `tokens::TokenForm`, as the form of the permissions package is `RoleForm`.
- Requires laravel-rust 0.3 (and its `laravel-rust-cache` 0.3, for the lookup places the guard holds).
- `crc` no longer comes with the framework, which brought it through sqlx; it is now one crate more in your tree.
- A token in the URL is refused as `?token=` too, as clients send it, where the value is one of the package's tokens:
  `400` with `Bearer error="invalid_request"`, as for `?access_token=`. A `token` holding anything else, such as an
  invitation's, still belongs to the application.
- Failed tokens and lookups at once count an IPv6 client by its /64 instead of its single address: a provider hands
  each client a whole /64 (RFC 4291, RFC 6177), so a guesser could take a fresh address for every 30 guesses. IPv4
  addresses count as before.
- The page command, the stored SHA-256 and its constant-time comparison come from `laravel-rust-support`, which all of
  this author's packages share; `sha2`, `subtle` and `hex` are no longer direct dependencies. Nothing changes in how
  tokens are stored: existing tokens keep working.
- `laravel api-tokens:ui` and `assert_ui_current` keep their messages. Where they differ: a file the command can't
  write, read or remove is an error line and exit code 1, as a missing component is, instead of failing the command;
  a file where the command needs a folder is named as in the way, instead of failing with "Not a directory"; a page
  reached through a symbolic link counts as outdated, as the command won't write through it.

### Documentation

- The README says under Limitations that revoking stops every request after it, not one whose guard read the token a
  moment before.
- The recipe for ending every token on a new password listens for `PasswordChanged` of laravel-rust-authentication
  first, in the transaction that changes the password, and says that revoking ends the agents laravel-rust-oauth
  connected too. The one for `Updated<User>` stays, for an application without that package.

### Semver

A minor release: the framework's types are part of the public API (the guard, the routes, the migrations), and they
are those of laravel-rust 0.3. `tokens::NewToken` is renamed to `tokens::TokenForm`; every other function and type of
the package and its signature stay, and `Holder`, `InvalidHolder` and `SecretHash` are added.

## 0.4.1 – 2026-12-09

### Documentation

- The README says under Limitations that the switch holds `true` or `false`: the framework counts any other
  value stored for `api_tokens` in the `features` table as on. Change it only through the package or `laravel::feature`.

## 0.4.0 – 2026-12-08

A holder can no longer give a token every ability, or keep tokens working after its account is closed, because the
application didn't think of it: both answers are now the application's own, and the compiler asks for them.

### Upgrading

1. Raise the dependency to `0.4`.
2. Write `may_use_tokens` and `may_grant` in every `impl HasApiTokens`. Until 0.3 both answered yes when left out;
   now a holder without them doesn't compile (`E0046`). Answer what your application already knows:

   ```rust,ignore
   impl HasApiTokens for User {
       // ...

       async fn may_use_tokens(&self) -> laravel::Result<bool> {
           Ok(self.is_active)
       }

       async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
           self.has_permission(ability.name()).await
       }
   }
   ```

   To keep the old behaviour for a holder that may really do everything, answer `Ok(true)` in both, and it says so in
   your code.
3. `routes()` brings the framework's `Authenticate` with it. Take it out of the group you mount them in:

   ```rust,ignore
   // before
   route.prefix("/settings").middleware(Authenticate).group(laravel_rust_api_tokens::routes);
   // now
   route.prefix("/settings").group(laravel_rust_api_tokens::routes);
   ```

4. Call `menu().await?` where you called `menu()`.
5. Take your scheduled task for `api-tokens:prune-expired` out: the package schedules it. Set
   `.keep_expired_for(...)`, such as `3.days()`, and `.prune_daily_at("HH:MM")` on the provider where 24 hours and
   03:17 UTC don't suit you.
6. Mind the switch: switched off, **no token signs anyone in any more**, MCP's and OAuth's included.

### Added

- The provider schedules `api-tokens:prune-expired` daily on one runner, with `keep_expired_for` and
  `prune_daily_at` to set. Without `--hours`, the command keeps tokens as long as the provider says.

### Changed

- **Switched off, no token works.** Until 0.3 the switch only hid the token pages and every token kept signing in.
  Now `ApiTokenGuard` and `authenticate` turn every token away with `401` while `api_tokens` is off: the check runs
  and refuses, it is never skipped. The switch is read once a token works and its holder is found, before the token
  is marked used, so a guess stores no switch and an application that reads its switches together in
  `find_token_holder` pays no query for it. The tokens stay, with their expiry, and work again once it is on.
  `menu()` lists nothing then.
- `menu()` is async and returns a `Result`, as it reads the switch.

- `HasApiTokens::may_use_tokens` and `HasApiTokens::may_grant` have no default any more. They were yes, so a holder
  that left them out could give a token `*` and kept working tokens after being deactivated.
- `routes()` lets only signed-in users through: a guest's browser is sent to the login page and comes back after
  signing in, a client that asks for JSON gets `401` as before. Mounted without `Authenticate`, they used to answer
  every guest `401`.

## 0.3.1 – 2026-12-07

### Added

- `HasApiTokens::forget_token_holder()` for a holder that is being deleted: it revokes the holder's tokens and then
  dispatches the new event `TokenHolderDeleted` with the holder's kind and key, also for a holder without tokens. Call
  it in the transaction that deletes the holder, so packages built on tokens, such as OAuth, remove what they keep for
  it in that transaction too.

## 0.3.0 – 2026-12-07

A token can be bound to one resource, as an OAuth authorization server issues them for an MCP endpoint, and can live
minutes instead of days.

### Upgrading

1. Raise the dependency to `0.3` and run `laravel migrate`: the migration adds the nullable column `resource` to
   `api_tokens`. Until it ran, every query of the tokens fails, which is why this is a minor release and not a patch.
2. Nothing else changes for the tokens you have. `resource` is `NULL` for every token issued before and for every token
   issued without `for_resource`, and such a token opens every route its abilities allow, as before: the guard,
   `authenticate` and `authenticate_for` let it in.
3. Code that builds an `ApiToken` by its fields, rather than through the package, names the new field `resource`.

### Added

- `PendingToken::for_resource(resource)`: binds the token to one resource (RFC 8707). Only
  `authenticate_for(request, resource)` with that resource lets it in; the guard and `authenticate` refuse it, so it
  opens no other route. Its issuer keeps its own limits: it doesn't count toward `max_tokens_per_holder`.
- `PendingToken::expires_in_minutes(minutes)`, for short-lived tokens such as an hour, at most as long as
  `max_lifetime_days` allows; outside it fails with `LIFETIME_OUT_OF_RANGE` under `expires_in_minutes`.
- `authenticate_for(request, resource)`: `authenticate` for the route that is `resource`.
- `ApiToken::find_token(plain_text)`: the working token a client presents, such as to revoke it (RFC 7009), without
  counting failures or noting it as used.
- The field `resource` on `ApiToken`, and on the events `TokenIssued` and `RevokedToken`, so a listener can tell an
  authorization server's tokens, which it replaces every hour, from those people issue.

### Semver

A minor release: a migration that must run, and a new public field on `ApiToken`, which isn't `#[non_exhaustive]`.
Every function and its signature stay.

## 0.2.3 – 2026-12-06

Issuing and revoking tokens is told as events, for an audit log or anything else that needs to know.

### Added

- The module `events`: `TokenIssued` with the token's holder, key, name, abilities and expiry, and `TokensRevoked` with
  the holder and the key and name of each revoked token (`RevokedToken`), one for each holder that had any. Neither
  carries the secret or its hash. They are dispatched inside the transaction that issues or deletes the tokens, from the
  page, the console commands, `HasApiTokens::create_token`, `ApiToken::revoke`, `HasApiTokens::revoke_tokens` and
  `revoke_tokens_of`. A listener with `#[listener(at_dispatch)]` acts in that transaction: an error it returns undoes the
  change.
- `revoke_tokens_held_by(kind, id)`: every token of a holder named by kind and key, for a page that looks after the
  tokens of every kind of holder, with the same event.

### Changed

- Revoking the tokens of one or several holders runs in a transaction that reads them under a lock before deleting them
  by key, so the event names exactly the tokens deleted: three queries more (the transaction's start and end, and the
  read), whatever the number of tokens. A token issued while every token of its holder is being revoked stays.
- `ApiToken::revoke` reads its token under a lock in a transaction, three queries more. It still deletes it as a model:
  listeners of `Deleted<ApiToken>` hear of it as before, and `TokensRevoked` follows in the same transaction.

### Semver

A patch release: the module, its types and `revoke_tokens_held_by` are new, the events `#[non_exhaustive]`; no
signature changed.

## 0.2.2 – 2026-12-06

Tested on every database laravel-rust supports: PostgreSQL, MySQL, MariaDB and SQLite.

### Changed

- Tested on PostgreSQL, MySQL 8.4, MariaDB 11.8 and SQLite: CI runs the tests on all four, and so does
  `scripts/rust-like-ci.sh`. The code needed no change; the test of the lock for a holder's tokens expects each
  database's own queries.

## 0.2.1 – 2026-12-05

### Added

- `revoke_tokens_of(&holders)` revokes the tokens of many holders at once, such as of the accounts a clean-up deletes, with one query and returns how many there were. `token_use_of(&holders)` reads for each holder, in their order, how many tokens it has and when one was last used, as a `TokenUse`, with one query, such as for a page of service accounts. Both take the holders themselves, so each holder's kind comes from its `holder_kind()` and can't name another kind's tokens, also when one type, such as an enum of users and service accounts, stands for several kinds. Applications no longer need to query `api_tokens` themselves for either.
- The README points to `ApiToken::has_every_ability()` for telling a token given every ability, rather than looking for the stored `*`.

## 0.2.0 – 2026-12-05

### Changed (breaking)

- `NewAccessToken::plain_text_token` is a `PlainTextToken` instead of a `String`. It has no `Display` and no `Serialize`, and its debug output is `PlainTextToken([redacted])`, so the whole token reaches a log line, a page or JSON only where the code asks for it. Call `expose()` where you show it or hand it to a client: `issued.plain_text_token.expose()`, or `.expose().to_owned()` for a `String` of your own.
- `accept_tokens_without_checksum()` lets in only tokens issued without a checksum: rows marked in the new column `issued_without_checksum`, which a migration of the package adds (false for every existing row). Before, it let in every token cut short of its checksum, also one the package issued, so a leaked token could be passed on in a form secret scanners don't recognise. An application that moved tokens of its own into `api_tokens` sets `issued_without_checksum = true` on those rows, such as in the migration that moved them; until then they are refused like a wrong token.
- Two `Ability` values are equal, and hash alike, when their names are, whatever their labels or `preselected` say: the name is what a token stores. Compare abilities with `==` instead of comparing their names; a `HashSet` of abilities holds each name once.

### Added

- `stored_holder_id`, a holder's key as its tokens store it in `holder_id`, such as for a log of what a token did, failing for a key that doesn't fit a signed 64-bit integer as issuing does.

## 0.1.2 – 2026-12-05

### Security

- `current_token()` and `CurrentToken` answer only for the request a token let in. They read the token's id from the request's context, which a queued job starts with, so in a job dispatched from such a request they still named the token, and any code writing `api_token_id` into the context decided what they held. Now the token is kept with the request alone: in a job they find none. `api_token_id` stays in the context for the log lines.
- The limit on a holder's working tokens holds when several are issued at the same moment. Counting and storing now run in one transaction under a lock for the holder: an advisory lock on PostgreSQL (with its default isolation level, `READ COMMITTED`; under `REPEATABLE READ` the count reads from before the lock and more get through, under `SERIALIZABLE` issuing at the same moment fails with a server error), a lock on the holder's tokens and the gap after them on MySQL and MariaDB (with the default isolation level, `REPEATABLE READ`); SQLite writes one transaction at a time. Before, two at once could both count one below the limit and both be stored.

### Changed

- A token whose shape or checksum is wrong no longer counts against its address's limit of 30 failed tokens a minute, and no longer takes a place among the lookups: it fails before anything is looked up, so it costs the database nothing. Behind a shared address, a client sending a broken token locked out everyone else for a minute. Tokens of the right shape whose id or secret is wrong count as before.

### Fixed

- `assert_ui_current` names a folder of the package's pages it can't read instead of taking it for empty.
- The README names the one moment a lookup's place isn't given back at once: when the client goes away while the cache is taking it. The place then comes back over the minute, as a failed token's does.
- The migration's comment names `revoke_tokens`, as `revoke_all_of` is no longer public.

### Internal

- The guard looks for a token in the URL with `form_urlencoded`, as the framework parses query strings, instead of a decoder of its own; the stored hash is written with `hex`. Both come with the framework already.
- The routes' switch is the framework's `RequireFeature`, answering `404` through `otherwise`; the menu takes the flag's name from `Feature::NAME`.
- The messages and `MESSAGES` come from one list, so the list can't miss one; the toasts are an enum and the shown token a struct instead of loose strings and JSON.
- `serde_json` is needed by the tests only.

## 0.1.1 – 2026-12-05

### Added

- `HasApiTokens::grantable`, which of several abilities the holder may give, for an application that answers them together, such as from the holder's permissions loaded once. It asks `may_grant` for each unless the application implements it.
- `ApiTokensServiceProvider::max_lookups_at_once`: how many tokens from one address are looked up at once, 100 unless set.

### Security

- A token keeps only the abilities its holder may still give. `may_grant` was asked only when a token was issued, so a token kept an ability after its holder lost the right to give it. Now the guard asks `may_grant` on every request, once for each of the token's abilities, and `ApiToken::can`, `RequireAbilities`, `CurrentToken` and `current_token()` see only what is still given: taking a right away from a holder takes it from their tokens with the next request. A token with every ability keeps `*` only while its holder may give every declared ability. If your `may_grant` is slow or cached across requests, make it cheap and drop the cache, or answer the abilities together in `grantable`.
- Failed tokens sent at once no longer pass the limit of 30 a minute per address. At most 100 tokens from one address are now looked up at once; more at the same moment get `429`, working ones too. A working token gives its place back when its lookup ends and a failed one keeps it, so a burst of guesses stops after about 100 lookups, and once 30 have failed nothing more is looked up. Clients that send in parallel from one address, such as agents or integrations behind a NAT or a company proxy, get in up to 100 at once and should stay below that, or raise it with `max_lookups_at_once`. When more arrive at once than the cache can hand out places for, those left without one, or whose failure can't be counted for the same reason, get `429` with `Retry-After: 1`, not an error. Every failure counts, so guesses that slip in a few at a time are held to 30 a minute too, and after a burst an address waits about two seconds for each failure over the limit. This uses the framework's `laravel-rust-cache` directly, for its `Bucket` that gives a place back, with the same requirement as `laravel-rust`, so it is the framework's own copy (see Limitations in the README).
- A token's name can't hold any character Unicode marks as default ignorable any more, such as the combining grapheme joiner (U+034F), variation selectors (U+FE0F) or the Hangul fillers, nor line or paragraph separators (U+2028, U+2029) or the blank braille pattern (U+2800), as it already couldn't hold control or format characters: such a name looked empty or like another one. Zero-width joiners and non-joiners stay allowed, as emoji and some scripts need them. A name with an emoji that carries U+FE0F, such as ❤️, is refused, too.
- A token never gains an ability through an application's `grantable`: the package keeps only the abilities it asked about, whatever `grantable` returns.
- The token page answers with `Cache-Control: no-store`, as the JSON answer with a new token already did: right after issuing it holds the token in plain text.

### Fixed

- The README names the `features` table the package's switch needs; without it the package's routes answer 500.
- The README's listener that revokes tokens on a new password imports `HasApiTokens`, without which it doesn't compile.
- The README says the limit on failed tokens counts per address, and that behind a proxy the application sets `trust_proxies`, or every client shares the proxy's address.
- `api-tokens:revoke-all` with a holder that doesn't exist, such as under a misspelt `--kind`, fails and names it instead of reporting 0 tokens revoked. Like `api-tokens:list`, it knows only holders that exist: a deleted holder's tokens go one by one with `api-tokens:revoke <id>`, or with `api-tokens:prune-expired` once they expire.
- The README says that an application from `laravel new --rust` runs `npx shadcn@latest init` before adding the page's components.

## 0.1.0 – 2026-12-05

First release. The tokens grew inside laravel-rust-mcp-access and moved into a package of their own, for any API.

### Added

- Personal API tokens held by users and other kinds of holder through `HasApiTokens`, keyed by the holder's own id type (`u64` as `laravel new --rust` makes it, or `i64`): `create_token` with abilities and a lifetime (`abilities` for the application's `Ability` constants, `abilities_named` for names arriving as text, `every_ability()`), `tokens`, and `revoke_tokens` on the holder itself, such as when it is deleted or its password changes. The holder's kind comes from `holder_kind()` alone, so one type, such as an enum of users and service accounts, can stand for several kinds.
- Tokens in the form `<prefix>_<id>_<secret><checksum>` with a prefix of the application's choice and a CRC32 checksum for secret scanners; only a SHA-256 hash of the secret is stored and compared in constant time. `accept_tokens_without_checksum()` lets in tokens without a checksum while an application moves over.
- Every token expires: 90 days unless chosen otherwise, at most 365, both set on the provider and checked when the application boots. A limit on working tokens per holder.
- `ApiTokenGuard` for `Authenticate::via`, answering as RFC 6750 asks: `WWW-Authenticate` with the reason, a token in the URL or a second `Authorization` header refused, every rejected token alike, 30 failed tokens a minute per address. `CurrentToken`, `current_token()` and `api_token_id` in the request's context.
- Abilities as `Ability` constants, checked as the application builds: `ApiToken::can`/`cant` and `RequireAbilities` take them, so a misspelt ability doesn't compile, and `Ability::new` refuses a misshapen name. A name declared twice stops the application when it boots; a route needing an ability the provider isn't given fails with 500 and names it in the log.
- `RequireAbilities` middleware with `all` and `any`, answering 403 with `insufficient_scope`.
- `MESSAGES`, every message the package answers with by a name with the package's prefix (`api_tokens_too_many_tokens`), for the application's translations.
- Routes for the signed-in user's tokens that answer JSON, and with the `ui` feature an Inertia page, written into the application with `laravel api-tokens:ui` and checked with `assert_ui_current`. Issuing asks for the password, 6 attempts a minute. The wording of the toasts is in `vendor/api-tokens/toasts.ts` of its own, to load with every page.
- The feature flag `api_tokens` (`management`) for the routes; tokens keep working while it is off.
- Console commands: `api-tokens:issue`, `api-tokens:list`, `api-tokens:revoke`, `api-tokens:revoke-all` and `api-tokens:prune-expired`.
- `menu()`, the package's page as data for the application's menu.
