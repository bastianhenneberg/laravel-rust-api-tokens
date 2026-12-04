//! What a token may be used for, declared in code by the application.

use serde::Serialize;

/// The ability that stands for every ability.
///
/// Such as for a token of a mobile app that does everything its user does. Give it only on purpose: a token with it
/// also reaches abilities the application declares later.
pub const EVERY_ABILITY: &str = "*";

/// Something a token may be allowed to do, such as `posts:read`, declared in code like a permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Ability {
    /// The stable key stored with each token, such as `posts:read`.
    pub name: &'static str,
    /// What people read on the token page, such as "Read posts", or the key of its translation.
    pub label: &'static str,
    /// Whether the token page ticks it for a new token.
    pub preselected: bool,
}

impl Ability {
    /// Declare an ability, usually as a `const`. The token page leaves it unticked: a new token gets what its holder
    /// chooses, nothing more.
    #[must_use]
    pub const fn new(name: &'static str, label: &'static str) -> Self {
        Self {
            name,
            label,
            preselected: false,
        }
    }

    /// The token page ticks it for a new token, such as reading, which almost every token needs.
    #[must_use]
    pub const fn preselected(self) -> Self {
        Self {
            preselected: true,
            ..self
        }
    }
}

/// Every ability the application declares, in the order the token page shows them.
#[derive(Debug, Clone, Default)]
pub struct Abilities {
    abilities: Vec<Ability>,
}

impl Abilities {
    /// The abilities, in this order.
    #[must_use]
    pub fn new(abilities: impl IntoIterator<Item = Ability>) -> Self {
        Self {
            abilities: abilities.into_iter().collect(),
        }
    }

    /// Every ability, in this order.
    pub fn iter(&self) -> impl Iterator<Item = &Ability> {
        self.abilities.iter()
    }

    /// The ability stored under `name`, if the application declares it.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<&Ability> {
        self.abilities.iter().find(|ability| ability.name == name)
    }
}
