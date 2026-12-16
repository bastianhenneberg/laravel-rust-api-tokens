// The user as a holder of tokens, as the README connects it.
impl laravel_rust_api_tokens::HasApiTokens for User {
    type Key = u64;

    async fn find_token_holder(kind: &str, id: u64) -> laravel::Result<Option<Self>> {
        if kind != laravel_rust_api_tokens::USER {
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

    async fn may_grant(&self, _ability: &laravel_rust_api_tokens::Ability) -> laravel::Result<bool> {
        Ok(true)
    }
}
