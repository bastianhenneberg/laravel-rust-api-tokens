//! Every message the package answers with: the errors of the guard, the middleware and issuing, as English sentences.

laravel_rust_support::messages! {
    prefix = "api_tokens_";

    /// The message of a `401`: the request carries no token, or one that doesn't work.
    UNAUTHENTICATED = "Unauthenticated.";
    /// The message of the `400` for a token in the URL.
    TOKEN_IN_URL = "Send the token in the Authorization header, not in the URL.";
    /// The message of the `400` for a request with more than one `Authorization` header.
    SEVERAL_TOKENS = "Send one Authorization header.";
    /// The message of a `403` for a token without the ability a route needs.
    MISSING_ABILITY = "The token may not do this.";
    /// The error under `name` when the holder already has as many working tokens as allowed.
    TOO_MANY_TOKENS = "There are as many tokens as allowed. Revoke one first.";
    /// The error under `abilities` for one the application doesn't declare.
    UNKNOWN_ABILITY = "This ability doesn't exist.";
    /// The error under `abilities` for one the holder may not give a token.
    ABILITY_NOT_GRANTABLE = "You may not give a token this ability.";
    /// The error under `name` after too many tries to issue a token, with the seconds until the next one for
    /// `:seconds`. A JSON client gets it with `429` and `Retry-After`.
    ISSUING_THROTTLED = "Too many tries to issue a token. Please try again in :seconds seconds.";
    /// [`ISSUING_THROTTLED`] when one second is left.
    ISSUING_THROTTLED_ONE_SECOND = "Too many tries to issue a token. Please try again in 1 second.";
    /// The error under `expires_in_days` when it is 0 or more than the application allows.
    LIFETIME_OUT_OF_RANGE = "Choose a lifetime the application allows.";
}
