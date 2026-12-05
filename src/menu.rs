//! The package's page for the application's menu, as data: where it shows up is the application's decision.

use laravel::feature::Feature;
use laravel::prelude::*;
use serde::Serialize;

/// A page of the package an application may list in its menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MenuItem {
    /// The key of its name in the package's wording, such as `api-tokens.title`.
    pub label: &'static str,
    /// Where it is, as the application mounted [`routes`](crate::routes).
    pub href: String,
    /// The flag that has to be on for the page to answer: [`management`](crate::management)'s name.
    pub flag: &'static str,
}

/// The pages of the package, in menu order: the signed-in user's tokens.
///
/// # Errors
///
/// When [`routes`](crate::routes) aren't mounted.
pub fn menu() -> laravel::Result<Vec<MenuItem>> {
    Ok(vec![MenuItem {
        label: "api-tokens.title",
        href: route!(crate::tokens::index)?,
        flag: <crate::management as Feature>::NAME,
    }])
}
