# The README's examples, compiled

The README shows each example as you would write it. Here each one, under the README's section it stands in, has what it
needs around it to compile, in lines starting with `#` that rustdoc hides: `cargo test --doc --all-features` compiles
them, and `tests/readme.rs` checks that both READMEs show the same code as these, the German one with its comments
translated.

## Example 1 – the introduction

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/posts.rs"));
# use laravel::auth::Authenticate;
use laravel_rust_api_tokens::{Ability, ApiTokenGuard, HasApiTokens, RequireAbilities};

pub const READ_POSTS: Ability = Ability::new("posts:read", "Read posts");

# async fn issue(user: User) -> laravel::Result<()> {
let issued = user.create_token("iPhone").abilities([READ_POSTS]).await?;
issued.plain_text_token.expose(); // lrt_42_…, shown once
# Ok(())
# }
# fn main() {
# laravel::Application::configure().with_routing(|routing, _| {

routing.api(|route| {
    route.middleware(Authenticate::via::<ApiTokenGuard<User>>()).group(|route| {
        route.get("/posts", posts::index).middleware(RequireAbilities::all([READ_POSTS]));
    });
});
# });
# }
```

## Example 2 – Register the provider

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel::Application;
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider};

pub const READ_POSTS: Ability = Ability::new("posts:read", "Read posts").preselected();
pub const WRITE_POSTS: Ability = Ability::new("posts:write", "Write posts");

# fn main() {
Application::configure()
    .with_providers(|providers| {
        providers.add(
            ApiTokensServiceProvider::new::<User>()
                .prefix("blog")
                .abilities(Abilities::new([READ_POSTS, WRITE_POSTS])),
        );
    })
# ;
# }
```

## Example 3 – Migrate

```rust,no_run
// database/migrations/2026_01_01_000000_create_features_table.rs
laravel::feature::table!();
# fn main() {}
```

## Example 4 – Connect users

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

## Example 5 – Connect users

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

## Example 6 – What only your application knows

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/posts.rs"));
# use laravel_rust_api_tokens::Ability;
# pub const READ_POSTS: Ability = Ability::new("posts:read", "Read posts");
# pub const WRITE_POSTS: Ability = Ability::new("posts:write", "Write posts");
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

## Example 7 – What only your application knows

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

## Example 8 – What only your application knows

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

## Example 9 – What only your application knows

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

## Example 10 – Switch it on

```rust,no_run
# async fn switch_off() -> laravel::Result<()> {
laravel::feature::deactivate(laravel_rust_api_tokens::management).await?;
# Ok(())
# }
```

## Example 11 – The page

```rust,no_run
#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_api_tokens::assert_ui_current("resources/js");
}
# fn main() {}
```

## Example 12 – Using tokens

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel::auth::Authenticated;
# use laravel::http::NoContent;
# use laravel::prelude::*;
# pub const WRITE_POSTS: laravel_rust_api_tokens::Ability =
#     laravel_rust_api_tokens::Ability::new("posts:write", "Write posts");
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

## Example 13 – Using tokens

```rust,no_run
# fn main() {
# laravel::Application::configure()
.with_middleware(|middleware, _| {
    middleware.trust_proxies(["10.0.0.0/8"]); // your proxies' networks
})
# ;
# }
```

## Example 14 – Tokens for one resource

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel_rust_api_tokens::HasApiTokens;
# pub const READ_POSTS: laravel_rust_api_tokens::Ability =
#     laravel_rust_api_tokens::Ability::new("posts:read", "Read posts");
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

## Example 15 – Without Inertia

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

## Example 16 – Without Inertia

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

## Example 17 – Testing

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# use laravel::testing::prelude::*;
# use laravel_rust_api_tokens::HasApiTokens;
# pub const READ_POSTS: laravel_rust_api_tokens::Ability =
#     laravel_rust_api_tokens::Ability::new("posts:read", "Read posts");
# async fn posts_need_a_token(app: Application, user: User) -> laravel::Result<()> {
let token = user.create_token("test").abilities([READ_POSTS]).await?.plain_text_token.expose().to_owned();

app.get("/api/posts").token(&token).await.assert_ok();
# Ok(())
# }
# fn main() {}
```
