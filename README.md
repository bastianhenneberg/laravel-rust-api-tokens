# Laravel Rust API Tokens

Personal API tokens for [Laravel for Rust](https://github.com/laravel/rust-framework) applications: bearer tokens with
abilities and an expiry, for programs, scripts and agents.

This is a community package. It is not made, maintained or endorsed by Laravel.

[![crates.io](https://img.shields.io/crates/v/laravel-rust-api-tokens.svg)](https://crates.io/crates/laravel-rust-api-tokens)
[![docs.rs](https://img.shields.io/docsrs/laravel-rust-api-tokens)](https://docs.rs/laravel-rust-api-tokens)
[![CI](https://github.com/bastianhenneberg/laravel-rust-api-tokens/actions/workflows/ci.yml/badge.svg)](https://github.com/bastianhenneberg/laravel-rust-api-tokens/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/crates/l/laravel-rust-api-tokens.svg)](LICENSE)

[Deutsch](README.de.md)

- **Every token expires**, by default after 90 days unless its holder picks another lifetime, and after 365 at most;
  the application sets both.
- **Recognizable when leaked.** Tokens look like `lrt_42_<secret><checksum>`, with a prefix of your choice and a CRC32
  checksum, so a secret scanner given the pattern can tell a real token from a look-alike.
- **Only a hash is stored**, SHA-256, compared in constant time. The token itself is a `PlainSecret` that hides from
  `Debug` and has no `Display`.
- **Bearer tokens as in RFC 6750.** Tokens come in `Authorization: Bearer`, and one in the URL is refused, stricter
  than the RFC. A refused token gets `WWW-Authenticate` with `invalid_token`, `invalid_request` or
  `insufficient_scope`; a request without one gets a bare `Bearer` challenge, as the RFC asks.
- **Never more than its holder.** Every request asks again whether the holder may still give the token's abilities.
- **Guessing is slowed down** after 30 failed tokens a minute from one address.
- **Tokens for one resource** (RFC 8707), for an authorization server such as `laravel-rust-oauth`.
- **A page** where users issue and revoke their own tokens, for Inertia and React with the `ui` feature; without it,
  the same routes answer JSON.

## Quick start

Laravel for Rust 0.7 · Rust 1.99. You need a database driver, the framework's `features` table
(`laravel::feature::table!()`), which a new application doesn't have, and a user model that implements `HasApiTokens`:
who may use tokens and which abilities they may give. For the page (`ui`) you need Inertia with React,
`laravel-rust-wayfinder` 0.6 with its provider, the shadcn/ui components `laravel api-tokens:ui` names, and a
`DataTable` component of your own, handed to the page with `<ApiTokensUi DataTable={…}>`.

```sh
cargo add laravel-rust-api-tokens --features ui
```

Declare the abilities a token may get and register the provider:

```rust
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider, text};

pub const READ_POSTS: Ability = Ability::new("posts:read", text!("Read posts")).preselected();
pub const WRITE_POSTS: Ability = Ability::new("posts:write", text!("Write posts"));

Application::configure()
    .with_providers(|providers| {
        providers.add(
            ApiTokensServiceProvider::new::<User>()
                .abilities(Abilities::new([READ_POSTS, WRITE_POSTS])),
        );
    })
```

Every token begins with `lrt`, as in `lrt_42_…`. Secret scanners look for that prefix, so give your application one of
its own that tells its tokens apart: `.prefix("blog")` on the provider makes them `blog_42_…`.

```sh
laravel api-tokens:ui        # writes the page into resources/js
laravel wayfinder:generate   # writes the page's prop types
laravel migrate
```

Issue a token, and let routes take it:

```rust
use laravel::auth::Authenticate;
use laravel_rust_api_tokens::{ApiTokenGuard, HasApiTokens, RequireAbilities};

let issued = user.create_token("iPhone").abilities([READ_POSTS]).await?;
issued.plain_text_token.expose(); // lrt_42_…, shown once

routing.api(|route| {
    route.middleware(Authenticate::via::<ApiTokenGuard<User>>()).group(|route| {
        route.get("/posts", posts::index).middleware(RequireAbilities::all([READ_POSTS]));
    });
});
```

The [guide on docs.rs](https://docs.rs/laravel-rust-api-tokens) sets everything up step by step: the user, ending tokens
on a new password, the page, the routes, the console and the German translations.

## Laravel for Rust's own tokens

Since 0.6, Laravel for Rust issues
[personal access tokens](https://github.com/laravel/rust-framework/blob/v0.7.0/docs/api-authentication.md) itself:
hashed, with scopes and an expiry you may give them. For an application that needs no more, they are the simpler choice.
They don't do what this package adds:

- Every token expires, and one never does more than its holder may at that moment. The framework's, unless you say
  otherwise, may do everything and never expire.
- A new password can end them, and a holder who is barred is turned away.
- Guessing is slowed down, and a token in the URL or a second `Authorization` header is refused.
- Service accounts can hold tokens, a token can be bound to one resource, and there is a page to manage them.

The two live side by side, each on routes of its own: `Authenticate` takes the framework's tokens,
`Authenticate::via::<ApiTokenGuard<User>>()` this package's. On the package's routes the framework's checks count too:
`RequireScopes` and `user.token_can("posts:read")` in a policy know a token's abilities by their names. Tokens can't be
carried over from one to the other, as only a hash of each is stored. `laravel-rust-oauth` and
`laravel-rust-mcp-access` build on this package.

## Status

Early and moving with Laravel for Rust (0.x). A minor version can break your code; every break is listed in the
[CHANGELOG](CHANGELOG.md) with the steps to upgrade. Security fixes go to the latest minor version: report a
vulnerability privately as described in [SECURITY.md](SECURITY.md).

## License

MIT, see [LICENSE](LICENSE).
