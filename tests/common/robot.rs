// A second kind of holder, for the test files that need one.

use laravel_rust_api_tokens::{Ability, HasApiTokens};

/// A second kind of holder, which shares the `users` table's ids but none of its rows, and keys them as `u64`, as
/// an application from `laravel new --rust` does.
#[derive(Debug, Clone)]
pub struct Robot(pub u64);

impl Robot {
    /// The robot with the same number as the user `id`.
    pub fn numbered(id: i64) -> Self {
        Robot(id.unsigned_abs())
    }
}

impl HasApiTokens for Robot {
    type Key = u64;

    fn find_token_holder(kind: &str, id: u64) -> impl Future<Output = laravel::Result<Option<Self>>> + Send {
        std::future::ready(Ok((kind == "robot").then_some(Robot(id))))
    }

    fn holder_kind(&self) -> &'static str {
        "robot"
    }

    fn token_holder_id(&self) -> u64 {
        self.0
    }

    fn may_use_tokens(&self) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(true))
    }

    // A robot holds no rights a token could outlive, so it may give every ability.
    fn may_grant(&self, _ability: &Ability) -> impl Future<Output = laravel::Result<bool>> + Send {
        std::future::ready(Ok(true))
    }
}
