# The README's examples, compiled

The README shows each example as you would write it. Here each one has what it needs around it to compile, in lines
starting with `#` that rustdoc hides: `cargo test --doc --all-features` compiles them, and `tests/readme.rs` checks
that both READMEs show the same code as these, the German one with its comments translated. The guide's examples, in
`docs/guide.md`, are compiled as part of the crate's documentation.

## Example 1 – Quick start: the provider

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

## Example 2 – Quick start: a token and its routes

```rust,no_run
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/user.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/holder.rs"));
# include!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/doctests/posts.rs"));
use laravel::auth::Authenticate;
use laravel_rust_api_tokens::{ApiTokenGuard, HasApiTokens, RequireAbilities};

# use laravel_rust_api_tokens::{Ability, text};
# pub const READ_POSTS: Ability = Ability::new("posts:read", text!("Read posts"));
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
