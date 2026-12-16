// The application's handlers for posts that the README's routes name.
pub mod posts {
    pub async fn index() -> &'static str {
        "[]"
    }

    pub async fn store() -> &'static str {
        "{}"
    }
}
