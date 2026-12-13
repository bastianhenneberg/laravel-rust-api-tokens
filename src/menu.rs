//! The package's page for the application's menu, as data: where it shows up is the application's decision.

use laravel::feature::{self, Feature};
use laravel::prelude::*;
pub use laravel_rust_support::MenuItem;

/// The pages of the package, in menu order: the signed-in user's tokens.
///
/// None while the package is [switched off](crate::management): its pages answer `404` then.
///
/// # Errors
///
/// When the switch can't be read, or [`routes`](crate::routes) aren't mounted.
pub async fn menu() -> laravel::Result<Vec<MenuItem>> {
    if !feature::active(crate::management).await? {
        return Ok(Vec::new());
    }

    Ok(vec![MenuItem::new(
        "api-tokens.title",
        route!(crate::tokens::index)?,
        <crate::management as Feature>::NAME,
    )])
}
