// The application's user model the README's examples share, as `laravel new --rust` writes it.
#[laravel::model::model]
#[derive(laravel::auth::Authenticatable)]
pub struct User {
    pub id: u64,
    #[auth(username)]
    pub email: String,
    #[serde(skip)]
    pub password: laravel::hash::PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<laravel::auth::RememberToken>,
    #[default]
    pub is_active: bool,
    #[default]
    pub credentials_changed_at: Option<laravel::time::Timestamp>,
}
