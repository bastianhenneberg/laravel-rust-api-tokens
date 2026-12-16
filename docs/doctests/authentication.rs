// laravel-rust-authentication isn't a dependency of this crate: this stands in for its event, with its field's type.
pub mod laravel_rust_authentication {
    pub mod events {
        #[derive(Debug, Clone, laravel::event::Event)]
        pub struct PasswordChanged {
            pub user_id: i64,
        }
    }
}
