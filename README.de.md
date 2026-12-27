# Laravel Rust API Tokens

Persönliche API-Tokens für Anwendungen mit [Laravel for Rust](https://github.com/laravel/rust-framework):
Bearer-Tokens mit Fähigkeiten und Ablaufdatum, für Programme, Skripte und Agenten.

Das ist ein Community-Paket. Laravel stellt es nicht her, pflegt es nicht und befürwortet es nicht.

[![crates.io](https://img.shields.io/crates/v/laravel-rust-api-tokens.svg)](https://crates.io/crates/laravel-rust-api-tokens)
[![docs.rs](https://img.shields.io/docsrs/laravel-rust-api-tokens)](https://docs.rs/laravel-rust-api-tokens)
[![CI](https://github.com/bastianhenneberg/laravel-rust-api-tokens/actions/workflows/ci.yml/badge.svg)](https://github.com/bastianhenneberg/laravel-rust-api-tokens/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/crates/l/laravel-rust-api-tokens.svg)](LICENSE)

[English](README.md)

- **Jedes Token läuft ab**, ab Werk nach 90 Tagen, wenn sein Inhaber keine andere Laufzeit wählt, und nach höchstens
  365; beides legt die Anwendung fest.
- **Erkennbar, wenn es durchsickert.** Tokens sehen aus wie `lrt_42_<secret><checksum>`, mit einem Präfix deiner Wahl
  und einer CRC32-Prüfsumme, sodass ein Secret-Scanner, der das Muster kennt, ein echtes Token von einem ähnlich
  aussehenden unterscheidet.
- **Gespeichert wird nur ein Hash**, SHA-256, verglichen in konstanter Zeit. Das Token selbst ist ein `PlainSecret`,
  das sich vor `Debug` verbirgt und kein `Display` hat.
- **Bearer-Tokens nach RFC 6750.** Tokens kommen in `Authorization: Bearer`, und eines in der URL wird abgelehnt,
  strenger als das RFC. Ein abgelehntes Token bekommt `WWW-Authenticate` mit `invalid_token`, `invalid_request` oder
  `insufficient_scope`; eine Anfrage ohne Token bekommt eine schlichte `Bearer`-Aufforderung, wie das RFC es verlangt.
- **Nie mehr als sein Inhaber.** Jede Anfrage fragt neu, ob der Inhaber die Fähigkeiten des Tokens noch geben darf.
- **Raten wird gebremst** nach 30 falschen Tokens in einer Minute von einer Adresse.
- **Tokens für eine Ressource** (RFC 8707), für einen Autorisierungsserver wie `laravel-rust-oauth`.
- **Eine Seite**, auf der Benutzer ihre eigenen Tokens ausstellen und widerrufen, für Inertia und React mit dem Feature
  `ui`; ohne das Feature antworten dieselben Routen mit JSON.

## Schnellstart

Laravel for Rust 0.7 · Rust 1.99. Du brauchst einen Datenbanktreiber, die Tabelle `features` des Frameworks
(`laravel::feature::table!()`), die eine neue Anwendung nicht hat, und ein User-Model, das `HasApiTokens` implementiert:
wer Tokens nutzen darf und welche Fähigkeiten er geben darf. Für die Seite (`ui`) brauchst du Inertia mit React,
`laravel-rust-wayfinder` 0.6 mit seinem Provider, die shadcn/ui-Komponenten, die `laravel api-tokens:ui` nennt, und
eine eigene `DataTable`-Komponente, die die Seite über `<ApiTokensUi DataTable={…}>` bekommt.

```sh
cargo add laravel-rust-api-tokens --features ui
```

Die Fähigkeiten festlegen, die ein Token bekommen kann, und den Provider eintragen:

```rust
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider, text};

pub const READ_POSTS: Ability = Ability::new("posts:read", text!("Read posts")).preselected();
pub const WRITE_POSTS: Ability = Ability::new("posts:write", text!("Write posts"));

Application::configure()
    .with_providers(|providers| {
        providers.add(
            ApiTokensServiceProvider::new::<User>()
                .abilities(Abilities::new([READ_POSTS, WRITE_POSTS])),
        );
    })
```

Jedes Token beginnt mit `lrt`, etwa `lrt_42_…`. Secret-Scanner suchen nach diesem Präfix, also gib deiner Anwendung ein
eigenes, an dem man ihre Tokens erkennt: `.prefix("blog")` am Provider macht daraus `blog_42_…`.

```sh
laravel api-tokens:ui        # schreibt die Seite nach resources/js
laravel wayfinder:generate   # schreibt die Prop-Typen der Seite
laravel migrate
```

Ein Token ausstellen und Routen es annehmen lassen:

```rust
use laravel::auth::Authenticate;
use laravel_rust_api_tokens::{ApiTokenGuard, HasApiTokens, RequireAbilities};

let issued = user.create_token("iPhone").abilities([READ_POSTS]).await?;
issued.plain_text_token.expose(); // lrt_42_…, nur einmal sichtbar

routing.api(|route| {
    route.middleware(Authenticate::via::<ApiTokenGuard<User>>()).group(|route| {
        route.get("/posts", posts::index).middleware(RequireAbilities::all([READ_POSTS]));
    });
});
```

Die [Anleitung auf docs.rs](https://docs.rs/laravel-rust-api-tokens) richtet alles Schritt für Schritt ein (auf
Englisch): den Benutzer, das Ende der Tokens bei einem neuen Passwort, die Seite, die Routen, die Konsole und die
deutschen Übersetzungen.

## Die eigenen Tokens von Laravel for Rust

Seit 0.6 stellt Laravel for Rust selbst
[persönliche Zugriffstokens](https://github.com/laravel/rust-framework/blob/v0.7.0/docs/api-authentication.md) aus:
gehasht, mit Scopes und einem Ablauf, den du angeben kannst. Für eine Anwendung, die nicht mehr braucht, sind sie die
einfachere Wahl. Ihnen fehlt, was dieses Paket hinzufügt:

- Jedes Token läuft ab, und keines darf mehr als sein Inhaber in diesem Moment. Die des Frameworks dürfen ohne weitere
  Angabe alles und laufen nie ab.
- Ein neues Passwort kann sie beenden, und ein gesperrter Inhaber wird abgewiesen.
- Raten wird gebremst, und ein Token in der URL oder ein zweiter `Authorization`-Header wird abgelehnt.
- Auch Dienstkonten können Tokens haben, ein Token lässt sich an eine Ressource binden, und es gibt eine Seite zum
  Verwalten.

Beide laufen nebeneinander, jedes auf eigenen Routen: `Authenticate` nimmt die Tokens des Frameworks,
`Authenticate::via::<ApiTokenGuard<User>>()` die dieses Pakets. Auf dessen Routen gelten auch die Prüfungen des
Frameworks: `RequireScopes` und `user.token_can("posts:read")` in einer Policy kennen die Fähigkeiten eines Tokens unter
ihrem Namen. Übernehmen lassen sich Tokens nicht, weil von jedem nur ein Hash gespeichert ist. `laravel-rust-oauth` und
`laravel-rust-mcp-access` bauen auf diesem Paket auf.

## Stand

Früh und in Bewegung mit Laravel for Rust (0.x). Eine Minor-Version kann bestehenden Code brechen; jeder Bruch steht im
[CHANGELOG](CHANGELOG.md), mit den Schritten zum Umstieg. Sicherheitskorrekturen gibt es für die neueste Minor-Version:
Sicherheitslücken bitte vertraulich melden, wie in [SECURITY.md](SECURITY.md) beschrieben.

## Lizenz

MIT, siehe [LICENSE](LICENSE).
