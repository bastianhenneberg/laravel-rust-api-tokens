// A test application with users, the guard on `/api`, a login page, and the package's routes under
// `/settings`. Its helpers may `expect`: a failed setup should fail the test loudly.
#![cfg(test)]

use std::sync::atomic::{AtomicBool, Ordering};

use laravel::auth::{Auth, Authenticatable, Authenticate, RememberToken, RequireScopes};
use laravel::event::Event;
use laravel::foundation::ApplicationBuilder;
use laravel::hash::{Password, PasswordHash};
use laravel::http::Next;
#[cfg(feature = "ui")]
use laravel::inertia;
use laravel::lang;
use laravel::model::{self, Updated, create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::ValidRequest;
#[cfg(feature = "ui")]
use laravel::view::Html;
use laravel_rust_api_tokens::tokens::TokenForm;
use laravel_rust_api_tokens::{
    Abilities, Ability, ApiTokenGuard, ApiTokensServiceProvider, CurrentToken, HasApiTokens, IssuingLimit,
    RequireAbilities, USER, text,
};

laravel::db::migrations!(fn migrations = "tests/migrations");

pub const READ_POSTS: Ability = Ability::new("posts:read", text!("Read posts")).preselected();
pub const WRITE_POSTS: Ability = Ability::new("posts:write", text!("Write posts"));
pub const ADMINISTER: Ability = Ability::new("admin", text!("Administer"));
/// An ability the provider isn't given.
pub const DELETE_POSTS: Ability = Ability::new("posts:delete", text!("Delete posts"));

pub const PASSWORD: &str = "secret";

/// The resource `/api/resource` is, as a client names it to an authorization server.
pub const RESOURCE: &str = "https://example.com/api/resource";

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    #[auth(username)]
    pub name: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub is_active: bool,
    #[default]
    pub is_admin: bool,
    #[default]
    pub credentials_changed_at: Option<Timestamp>,
}

/// Whether the lookup of the user named `Slow` has begun.
pub static SLOW_LOOKUP_BEGUN: AtomicBool = AtomicBool::new(false);

/// Issuing the next token stops once, after it asked what its holder may give, until [`GO_ON`].
pub static STOP_AFTER_READING: AtomicBool = AtomicBool::new(false);
/// Issuing the next token stops once, after it held its holder, until [`GO_ON`].
pub static STOP_AFTER_HOLDING: AtomicBool = AtomicBool::new(false);
/// Whether issuing stopped at one of the two.
pub static STOPPED: AtomicBool = AtomicBool::new(false);
/// Lets issuing go on where it stopped.
pub static GO_ON: AtomicBool = AtomicBool::new(false);

/// Stops here when `stop` asks for it, at most ten seconds, so a test that forgets to say [`GO_ON`] fails instead of
/// hanging.
async fn stop_if_asked(stop: &AtomicBool) {
    if !stop.swap(false, Ordering::SeqCst) {
        return;
    }
    STOPPED.store(true, Ordering::SeqCst);
    for _ in 0..1000 {
        if GO_ON.load(Ordering::SeqCst) {
            return;
        }
        laravel::task::sleep(10.milliseconds()).await;
    }
}

impl HasApiTokens for User {
    type Key = i64;

    async fn find_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }
        let user = User::query().find(id).await?;
        // A lookup that never ends, for a client that goes away during it: it says it has begun, so the test knows when
        // the client holds its place.
        if user.as_ref().is_some_and(|user| user.name == "Slow") {
            SLOW_LOOKUP_BEGUN.store(true, Ordering::SeqCst);
            std::future::pending::<()>().await;
        }

        Ok(user)
    }

    // What the README tells an application to do: the row locked, so a new password waits for a token being issued.
    async fn hold_token_holder(kind: &str, id: i64) -> laravel::Result<Option<Self>> {
        if kind != USER {
            return Ok(None);
        }
        let user = User::query().filter(User::id.eq(id)).lock_for_update().first().await?;
        stop_if_asked(&STOP_AFTER_HOLDING).await;

        Ok(user)
    }

    fn token_holder_id(&self) -> i64 {
        self.id
    }

    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(self.is_active))
    }

    fn tokens_valid_since(&self) -> impl Future<Output = laravel::Result<Option<Timestamp>>> + Send {
        std::future::ready(Ok(self.credentials_changed_at))
    }

    fn may_grant(&self, ability: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(*ability != ADMINISTER || self.is_admin))
    }

    // Answers together, as from permissions loaded once, and carelessly: with everything Ada may give, not only what
    // was asked. Every test runs through it, so none passes if the package took more than was asked.
    async fn grantable(&self, _abilities: Vec<Ability>) -> laravel::Result<Vec<Ability>> {
        stop_if_asked(&STOP_AFTER_READING).await;
        let mut everything = vec![WRITE_POSTS, READ_POSTS, DELETE_POSTS];
        if self.is_admin {
            everything.push(ADMINISTER);
        }
        Ok(everything)
    }
}

impl User {
    pub async fn named(name: &str) -> laravel::Result<Self> {
        create!(User {
            name,
            password: PASSWORD,
            is_active: true,
        })
        .await
    }
}

#[cfg(feature = "ui")]
pub struct Pages;

#[cfg(feature = "ui")]
impl inertia::Middleware for Pages {
    fn root_view(&self, page: &inertia::RootPage<'_>) -> laravel::Result<Html> {
        Ok(Html::raw(format!(
            "<html><head>{}</head><body>{}</body></html>",
            page.head(),
            page.body()
        )))
    }
}

#[laravel::input]
#[validate(authenticated)]
struct NewPassword {
    #[validate(required)]
    password: Password,
}

pub fn provider() -> ApiTokensServiceProvider {
    ApiTokensServiceProvider::new::<User>()
        .prefix("test")
        .abilities(Abilities::new([READ_POSTS, WRITE_POSTS, ADMINISTER]))
        .max_tokens_per_holder(3)
}

pub fn configure(provider: ApiTokensServiceProvider) -> ApplicationBuilder {
    on_its_own_connections(provider).refresh_database()
}

/// The test application on its database itself, each request on a connection of its own from the pool, as the
/// application runs: without `refresh_database`, whose test runs every query on one connection to the writer.
pub fn on_its_own_connections(provider: ApiTokensServiceProvider) -> ApplicationBuilder {
    Application::configure()
        // Not the crate's own directory, whose `lang` the application would read as its own: the German texts must come
        // from the package.
        .for_testing(concat!(env!("CARGO_MANIFEST_DIR"), "/tests"))
        .with_migrations(migrations())
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
            auth.discover(env!("CARGO_CRATE_NAME"));
        })
        .with_providers(move |providers| {
            providers.add(provider);
            #[cfg(feature = "ui")]
            providers.add(laravel_rust_wayfinder::WayfinderServiceProvider::new());
        })
        .with_events(|events, _| {
            // What the README tells an application to do: a new password ends every token.
            events.listen(async |event: Event<Updated<User>>| {
                if event.changes.has(User::password) {
                    event.model.revoke_tokens().await?;
                }
                Ok::<_, laravel::Error>(())
            });
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                // A route that is a resource of its own, as an MCP endpoint is to an authorization server.
                route.get(
                    "/resource",
                    async |request: Request| match laravel_rust_api_tokens::authenticate_for::<User>(&request, RESOURCE)
                        .await?
                    {
                        Ok(authenticated) => Ok(authenticated.holder.name),
                        Err(rejection) => Err(rejection.into_error()),
                    },
                );
                route
                    .get("/greeting", async |user: Option<Authenticated<User>>| {
                        user.map_or_else(|| "Hello, guest".to_owned(), |user| format!("Hello, {}", user.name))
                    })
                    .middleware(Authenticate::via::<ApiTokenGuard<User>>().optional());
                route
                    .middleware(Authenticate::via::<ApiTokenGuard<User>>())
                    .group(|route| {
                        route.get("/me", async |user: Authenticated<User>| Json(user.0));
                        route.get("/token", async |token: CurrentToken| Json(token.into_token()));
                        route
                            .get("/posts", async || "posts")
                            .middleware(RequireAbilities::any([READ_POSTS, WRITE_POSTS]));
                        route
                            .post("/posts", async || "written")
                            .middleware(RequireAbilities::all([READ_POSTS, WRITE_POSTS]));
                        route
                            .delete("/posts", async || "deleted")
                            .middleware(RequireAbilities::all([DELETE_POSTS]));
                        route
                            .get("/admin", async || "administered")
                            .middleware(RequireAbilities::all([ADMINISTER]));
                        // The framework's own checks of what a token may do.
                        route
                            .get("/scoped/admin", async || "administered")
                            .middleware(RequireScopes::all([ADMINISTER.name()]));
                        route.get("/scoped", async |user: Authenticated<User>| {
                            Json([ADMINISTER, READ_POSTS, WRITE_POSTS].map(|ability| user.token_can(ability.name())))
                        });
                        route.delete("/logout", async |token: CurrentToken| {
                            token.revoke().await?;
                            Ok::<_, laravel::Error>(laravel::http::NoContent)
                        });
                    });
            });
            // Neither in `web` nor in `api`, where the framework sends a guest's browser to the login page.
            routing.routes(|route| {
                route
                    .get("/feed", async |user: Authenticated<User>| Json(user.0))
                    .middleware(Authenticate::via::<ApiTokenGuard<User>>());
            });
            routing.web(|route| {
                route.get("/login", login);
                route.post("/sign-in/{user}", async |auth: Auth<User>, user: User| {
                    auth.login(&user).await?;
                    Ok::<_, laravel::Error>("signed in")
                });
                route
                    .get("/me", async |user: Authenticated<User>| Json(user.0))
                    .middleware(Authenticate::via::<ApiTokenGuard<User>>().or_session());
                route.prefix("/settings").group(laravel_rust_api_tokens::routes);
                route.middleware(Authenticate).group(own_tokens);
                route.put("/password", async |auth: Auth<User>, input: Valid<NewPassword>| {
                    auth.update_password(&input.password).await?;
                    Ok::<_, laravel::Error>("changed")
                });
            });
        })
        .with_middleware(|middleware, _| {
            middleware.append(localize);
            #[cfg(feature = "ui")]
            middleware.web(|web| {
                web.append(inertia::middleware(Pages));
            });
        })
        .with_envs([
            ("DB_CONNECTION", "postgres"),
            ("MAIL_MAILER", "log"),
            ("SESSION_DRIVER", "memory"),
            // The limits count in each test's own database, as with the cache store `laravel new --rust` sets up.
            ("CACHE_STORE", "database"),
        ])
}

/// Forms of the application's own that issue tokens: one that confirms the password with the package's limit in front,
/// one without it, one that sets what 0.6.2 took for that limit's mark, and one for a resource, as an authorization
/// server issues.
fn own_tokens(route: &mut Router) {
    route
        .post(
            "/own-tokens/confirmed",
            async |auth: Auth<User>, input: ValidRequest<TokenForm>| {
                let (form, _) = input.into_parts();
                let me = auth.user().await?.ok_or_else(|| laravel::abort(401))?;
                Ok::<_, laravel::Error>(Json(me.create_token(form.name).await?.token))
            },
        )
        .middleware(IssuingLimit);
    route.post("/own-tokens", async |auth: Auth<User>| {
        let me = auth.user().await?.ok_or_else(|| laravel::abort(401))?;
        Ok::<_, laravel::Error>(Json(me.create_token("own").await?.token))
    });
    route.post("/own-tokens/marked", async |auth: Auth<User>| {
        laravel::context::add_hidden("api-tokens.issuing-counted", true);
        let me = auth.user().await?.ok_or_else(|| laravel::abort(401))?;
        Ok::<_, laravel::Error>(Json(me.create_token("marked").await?.token))
    });
    route.post("/own-tokens/resource", async |auth: Auth<User>| {
        let me = auth.user().await?.ok_or_else(|| laravel::abort(401))?;
        let issued = me.create_token("client").for_resource(RESOURCE).await?;
        Ok::<_, laravel::Error>(Json(issued.token))
    });
}

/// Answers in the language the client asks for.
#[laravel::http::middleware]
async fn localize(request: Request, next: Next) -> Response {
    if let Some(language) = request.header("accept-language") {
        lang::set_locale(language);
    }

    next.run(request).await
}

/// Where `Authenticate` sends a guest's browser.
#[laravel::auth::page(login)]
async fn login() -> &'static str {
    "login"
}

pub fn create() -> Application {
    configure(provider()).create()
}

/// Issues a token for `user` with these abilities.
pub async fn token_for(user: &User, abilities: &[Ability]) -> laravel::Result<String> {
    Ok(user
        .create_token("test")
        .abilities(abilities.iter().copied())
        .await?
        .plain_text_token
        .expose()
        .to_owned())
}
