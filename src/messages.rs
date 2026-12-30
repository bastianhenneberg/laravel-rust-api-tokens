//! Every message the package answers with: the errors of the guard, the middleware and issuing, as English sentences.
//!
//! The English text is the key of its translation in `lang`, which the framework looks up with `lang::get!`.

/// The message of a `401`: the request carries no token, or one that doesn't work.
pub const UNAUTHENTICATED: &str = "Unauthenticated.";
/// The message of the `400` for a token in the URL.
pub const TOKEN_IN_URL: &str = "Send the token in the Authorization header, not in the URL.";
/// The message of the `400` for a request with more than one `Authorization` header.
pub const SEVERAL_TOKENS: &str = "Send one Authorization header.";
/// The message of a `403` for a token without the ability a route needs.
pub const MISSING_ABILITY: &str = "The token may not do this.";
/// The error under `name` when the holder already has as many working tokens as allowed.
pub const TOO_MANY_TOKENS: &str = "There are as many tokens as allowed. Revoke one first.";
/// The error under `name` when the holder changed while the token was being issued: its credentials changed, such as
/// at a new password, it may no longer use tokens, or it is gone. No token was issued.
pub const HOLDER_CHANGED: &str =
    "Your account changed meanwhile, so no token was issued. Sign in again and try once more.";
/// The error under `abilities` for one the application doesn't declare.
pub const UNKNOWN_ABILITY: &str = "This ability doesn't exist.";
/// The error under `abilities` for one the holder may not give a token.
pub const ABILITY_NOT_GRANTABLE: &str = "You may not give a token this ability.";
/// The error under `name` after too many tries to issue a token, with the seconds until the next one for
/// `:seconds`. A JSON client gets it with `429` and `Retry-After`.
pub const ISSUING_THROTTLED: &str = "Too many tries to issue a token. Please try again in :seconds seconds.";
/// [`ISSUING_THROTTLED`] when one second is left, its singular for `lang::choice!`.
pub const ISSUING_THROTTLED_ONE_SECOND: &str = "Too many tries to issue a token. Please try again in 1 second.";
/// The error under `expires_in_days` when it is 0 or more than the application allows.
pub const LIFETIME_OUT_OF_RANGE: &str = "Choose a lifetime the application allows.";
