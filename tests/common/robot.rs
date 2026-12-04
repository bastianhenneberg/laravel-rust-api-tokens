// A second kind of holder, for the test files that need one.

use laravel_rust_api_tokens::HasApiTokens;

/// A second kind of holder, which shares the `users` table's ids but none of its rows.
#[derive(Debug, Clone)]
pub struct Robot(pub i64);

impl HasApiTokens for Robot {
    fn find_token_holder(kind: &str, id: i64) -> impl Future<Output = laravel::Result<Option<Self>>> + Send {
        std::future::ready(Ok((kind == "robot").then_some(Robot(id))))
    }

    fn holder_kind(&self) -> &'static str {
        "robot"
    }

    fn token_holder_id(&self) -> i64 {
        self.0
    }
}
