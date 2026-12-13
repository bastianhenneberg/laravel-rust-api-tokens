# Laravel Rust API Tokens

Programme und Geräte melden sich mit einem Token statt mit einem Passwort an. Jedes Token handelt als sein Inhaber im Rahmen seiner Fähigkeiten, läuft immer ab und lässt sich jederzeit widerrufen.

Persönliche API-Tokens für Anwendungen mit [Laravel for Rust](https://laravel.com/rust/docs), im Sinne der API-Tokens von [Laravel Sanctum](https://laravel.com/docs/sanctum).

Dies ist ein Community-Paket. Es wird nicht von Laravel erstellt, gepflegt oder empfohlen. English: [README.md](https://github.com/bastianhenneberg/laravel-rust-api-tokens/blob/main/README.md).

**Frühe Version.** Dieses Paket ist jung, seine API kann sich bis 1.0 noch ändern. Die Versionen folgen semver: Eine Änderung, die bestehenden Code bricht, kommt mit einer neuen Minor-Version (0.x) und einem Eintrag in CHANGELOG.md. Es ist bereits in einer echten Anwendung im Einsatz. Sicherheitslücken bitte vertraulich melden, wie in [SECURITY.md](https://github.com/bastianhenneberg/laravel-rust-api-tokens/blob/main/SECURITY.md) beschrieben.

```rust,ignore
use laravel_rust_api_tokens::{Ability, ApiTokenGuard, HasApiTokens, RequireAbilities};

pub const READ_POSTS: Ability = Ability::new("posts:read", "Read posts");

let issued = user.create_token("iPhone").abilities([READ_POSTS]).await?;
issued.plain_text_token.expose(); // lrt_42_…, nur einmal sichtbar

routing.api(|route| {
    route.middleware(Authenticate::via::<ApiTokenGuard<User>>()).group(|route| {
        route.get("/posts", posts::index).middleware(RequireAbilities::all([READ_POSTS]));
    });
});
```

- **Jedes Token läuft ab.** Nach 90 Tagen, wenn der Inhaber keine andere Laufzeit wählt, nach höchstens 365. Tokens, die nie ablaufen, gibt es nicht.
- **Erkennbar, wenn es durchsickert.** Tokens sehen aus wie `lrt_42_<Geheimnis><Prüfsumme>`: ein Präfix deiner Wahl, damit Secret-Scanner wissen, wessen Token sie gefunden haben, und eine CRC32-Prüfsumme, mit der sie echte Tokens von ähnlich aussehenden unterscheiden, ohne nachzufragen.
- **Nichts zu holen in der Datenbank, nichts, was aus Versehen durchsickert.** Gespeichert wird nur ein SHA-256-Hash des Geheimnisses, verglichen in konstanter Zeit. Das ganze Token ist nach dem Ausstellen ein `PlainSecret`: kein `Display`, kein `Serialize` und `[removed]` in der Debug-Ausgabe, es erscheint also nur dort, wo dein Code `expose()` aufruft. Sein Geheimnis kommt vom Betriebssystem, und ein System ohne Zufall lässt die Anfrage scheitern, statt den Server abstürzen zu lassen.
- **Wie RFC 6750 es verlangt.** Das Token kommt im Header `Authorization: Bearer`, nie in der URL. Eine abgewiesene Anfrage bekommt `WWW-Authenticate` mit dem Grund, und jedes abgewiesene Token sieht von außen gleich aus.
- **Nie mehr als sein Inhaber.** Jede Anfrage fragt neu, ob der Inhaber die Fähigkeiten des Tokens noch geben darf: Nimmst du einem Benutzer ein Recht, verlieren es seine Tokens mit der nächsten Anfrage.
- **Raten hört auf.** Nach 30 falschen Tokens in einer Minute von einer Adresse wartet diese Adresse, und es wird nichts mehr nachgeschlagen, auch wenn die Versuche gleichzeitig kommen. Wer ein Token ausstellt, bestätigt es mit dem Passwort, 6 Versuche pro Minute je Konto und über die Stunde 20 auf einmal, danach einer alle drei Minuten, von welcher Adresse und über welche Route einer Anfrage auch immer; ein Versuch darüber sagt dem Benutzer, wie viele Sekunden er warten muss, im Formular beim Namen des Tokens, und ein Versuch, der die Stunde aufbraucht, meldet `IssuingLimitReached`, höchstens einmal pro Stunde, damit du den Benutzer benachrichtigen kannst.
- **Eine Seite im Aussehen deiner Anwendung.** Mit dem Feature `ui` eine Inertia-Seite, auf der Benutzer ihre eigenen Tokens ausstellen und widerrufen.

## Voraussetzungen

- Rust 1.99 oder neuer
- `laravel-rust` 0.3 mit einem Datenbanktreiber, und die Tabelle `features` (`laravel::feature::table!()`), in der der Schalter des Pakets liegt. Getestet sind PostgreSQL, MySQL 8.4, MariaDB 11.8 und SQLite.

| Feature | Standard | Was es tut |
| --- | --- | --- |
| `ui` | nein | Die Seite, auf der Benutzer ihre Tokens verwalten, mit Inertia gerendert, und `laravel api-tokens:ui`. Ohne antworten dieselben Routen mit JSON. |

## 1. Installieren

```sh
cargo add laravel-rust-api-tokens               # Kern und JSON-Routen
cargo add laravel-rust-api-tokens --features ui  # mit der Seite
```

Mit `ui` danach `laravel api-tokens:ui` ausführen: Es schreibt die Seite nach `resources/js` (siehe [Die Seite](#die-seite)).

Die Seite ist aus den [shadcn/ui](https://ui.shadcn.com)-Komponenten deiner Anwendung gebaut: `badge`, `button`, `checkbox`, `dialog`, `field`, `input`, `label` und `radio-group`. Solange eine fehlt, schreibt der Befehl nichts und nennt die fehlenden. Eine Anwendung aus `laravel new --rust` hat noch kein shadcn/ui; `init` richtet es zuerst ein:

```sh
npx shadcn@latest init
npx shadcn@latest add badge button checkbox dialog field input label radio-group
```

## 2. Provider registrieren

Lege fest, welche Fähigkeiten ein Token bekommen kann, und wähle dein Präfix:

```rust,ignore
use laravel_rust_api_tokens::{Abilities, Ability, ApiTokensServiceProvider};

pub const READ_POSTS: Ability = Ability::new("posts:read", "Read posts").preselected();
pub const WRITE_POSTS: Ability = Ability::new("posts:write", "Write posts");

Application::configure()
    .with_providers(|providers| {
        providers.add(
            ApiTokensServiceProvider::new::<User>()
                .prefix("blog")
                .abilities(Abilities::new([READ_POSTS, WRITE_POSTS])),
        );
    })
```

| Option | Standard | Was sie tut |
| --- | --- | --- |
| `prefix(..)` | `lrt` | Womit jedes Token beginnt: 1 bis 16 Kleinbuchstaben und Ziffern. Eine spätere Änderung beendet kein Token. |
| `abilities(..)` | keine | Die Fähigkeiten, die ein Token bekommen kann, jeder Name einmal. Ein Label ist der Text oder ein Schlüssel deiner Übersetzungen. |
| `lifetime_in_days(..)` | 90 | Wie lange ein Token gilt, wenn sein Inhaber keine andere Laufzeit wählt. |
| `max_lifetime_in_days(..)` | 365 | Wie lange ein Token höchstens gilt. |
| `max_tokens_per_holder(..)` | 20 | Wie viele gültige Tokens ein Inhaber zugleich haben darf, auch wenn mehrere im selben Moment ausgestellt werden. |
| `max_lookups_at_once(..)` | 100 | Wie viele Tokens einer Adresse gleichzeitig nachgeschlagen werden; weitere im selben Moment bekommen 429, auch funktionierende. |
| `accept_tokens_without_checksum()` | aus | Nur für den Umzug von eigenen Tokens, siehe [Umzug](#umzug). |

Eine Wahl, die keinen Sinn ergibt, etwa eine Laufzeit über der längsten, hält die Anwendung beim Start an.

## 3. Migrieren

```sh
laravel migrate
```

Das legt `api_tokens` an. Die Routen des Pakets fragen bei jeder Anfrage ihren [Schalter](#6-einschalten), den das Framework in der Tabelle `features` hält; eine Anwendung ohne sie beantwortet sie mit 500. Hat deine sie noch nicht, leg vor dem Migrieren ihre Migration an:

```rust,ignore
// database/migrations/2026_01_01_000000_create_features_table.rs
laravel::feature::table!();
```

## 4. Benutzer anbinden

Implementiere `HasApiTokens` für dein Benutzer-Model:

```rust,ignore
use laravel_rust_api_tokens::{Ability, HasApiTokens, USER};

impl HasApiTokens for User {
    type Key = u64;

    async fn find_token_holder(kind: &str, id: u64) -> laravel::Result<Option<Self>> {
        if kind != USER {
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

    async fn may_grant(&self, ability: &Ability) -> laravel::Result<bool> {
        self.has_permission(ability.name()).await
    }
}
```

`Key` ist der Typ der Benutzer-Id: `u64` in einer Anwendung aus `laravel new --rust`, `i64`, wo deine Models ihn nutzen. Tokens speichern ihn als vorzeichenbehaftete 64-Bit-Zahl `holder_id`, darum kann eine Id über `i64::MAX` kein Token haben.

Zwei Antworten gibst immer du, ohne sie kompiliert ein `User` nicht: `may_use_tokens`, bei jeder Anfrage gefragt, damit die Tokens eines gesperrten Kontos sofort aufhören; und `may_grant`, ob der Benutzer einem Token eine Fähigkeit geben darf, etwa wenn er die Berechtigung hat, für die sie steht. Es wird beim Ausstellen gefragt und wieder bei jeder Anfrage des Tokens, einmal je Fähigkeit: Ein Token behält nur die Fähigkeiten, die sein Inhaber noch geben darf, nimmst du ihm also eine Berechtigung, verlieren seine Tokens sie sofort. Halte die Antwort billig, etwa mit einem Wert, den die Anfrage schon geladen hat; cache sie nicht über Anfragen hinweg, sonst lebt ein entzogenes Recht weiter, bis der Cache es vergisst. Kommen die Antworten aus einer Quelle, etwa den Berechtigungen des Benutzers, beantworte sie zusammen in `grantable`: Es bekommt die fraglichen Fähigkeiten auf einmal und fragt sonst `may_grant` für jede. Ein Token handelt immer als sein Inhaber, mit dessen eigenen Rechten.

Setze auch `tokens_valid_since`, für jeden Inhaber, dessen Anmeldedaten sich ändern können: Tokens, die vor dem zurückgegebenen Zeitpunkt ausgestellt wurden, werden bei jeder Anfrage abgelehnt, etwa alle von vor dem letzten neuen Passwort. Das ist der Security Stamp von ASP.NET Identity, und RFC 9700 §4.14.2 verlangt dasselbe von den Refresh-Tokens in OAuth nach einem Passwortwechsel. Es hält, wie auch immer die Tokens den Wechsel überstanden haben: Ein Listener, der sie beim neuen Passwort widerruft, räumt nur auf und verpasst, was geschah, während er nicht lief, etwa in einem Bau der Anwendung ohne ihn. Ein Token aus genau diesem Moment, etwa direkt nach dem Wechsel in derselben Anfrage, funktioniert weiter. Die Vorgabe ist `None`, die kein Token wegen seines Alters ablehnt; setze sie also:

```rust,ignore
    async fn tokens_valid_since(&self) -> laravel::Result<Option<Timestamp>> {
        Ok(self.credentials_changed_at) // von der Anwendung geschrieben, wenn sich das Passwort ändert
    }
```

Speichere diesen Zeitpunkt mindestens so genau, wie das Paket `created_at` eines Tokens speichert: Auf ganze Sekunden gekürzt liegt er vor dem Wechsel, und ein Token, das in derselben Sekunde davor ausgestellt wurde, funktioniert weiter.

Eine andere Art Inhaber, etwa ein Dienstkonto, gibt ein eigenes `holder_kind` zurück; seine Routen nehmen seine Tokens über `ApiTokenGuard<ServiceAccount>` an.

## 5. Was nur deine Anwendung weiß

Welche Routen Tokens annehmen und wann Tokens enden. Setze den Guard vor deine API und die Routen des Pakets unter das Präfix deiner Einstellungen. Sie bringen `Authenticate` mit, ein Gast landet also auf deiner Login-Seite:

```rust,ignore
use laravel::auth::Authenticate;
use laravel_rust_api_tokens::{ApiTokenGuard, RequireAbilities};

routing.api(|route| {
    route.middleware(Authenticate::via::<ApiTokenGuard<User>>()).group(|route| {
        route.get("/posts", posts::index).middleware(RequireAbilities::any([READ_POSTS, WRITE_POSTS]));
        route.post("/posts", posts::store).middleware(RequireAbilities::all([WRITE_POSTS]));
    });
});

routing.web(|route| {
    route.prefix("/settings").group(laravel_rust_api_tokens::routes);
});
```

Ein neues Passwort sollte jedes Token beenden. Das Paket kennt deinen Passwortwechsel nicht, also hör darauf. Mit `laravel-rust-authentication` hörst du auf dessen `PasswordChanged`, das genau für ein neues Passwort kommt, im Profil geändert oder über einen Link gewählt:

```rust,ignore
use laravel::event::{Event, listener};
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_authentication::events::PasswordChanged;

#[listener(at_dispatch)]
pub async fn revoke_tokens_after_a_new_password(event: Event<PasswordChanged>) -> laravel::Result<()> {
    if let Some(user) = User::query().find(event.user_id).await? {
        user.revoke_tokens().await?;
    }

    Ok(())
}
```

`at_dispatch` führt ihn in der Transaktion aus, die das Passwort ändert: Beides geschieht oder keines. Ohne dieses Paket hörst du in `src/app.rs` auf das Speichern des Passworts am Model:

```rust,ignore
use laravel::event::Event;
use laravel::model::Updated;
use laravel_rust_api_tokens::HasApiTokens;

.with_events(|events, _| {
    events.listen(async |event: Event<Updated<User>>| {
        if event.changes.has(User::password) {
            event.model.revoke_tokens().await?;
        }
        Ok::<_, laravel::Error>(())
    });
})
```

Das hört jedes Speichern über das Model, `Auth::update_password` eingeschlossen, aber kein Passwort, das eine Abfrage schreibt. Widerrufen schickt `TokensRevoked`, also beendet `laravel-rust-oauth` auch die Agenten, die mit diesen Tokens verbunden sind. Tokens merken sich Art und Schlüssel ihres Inhabers, keinen Fremdschlüssel; rufe also dort, wo ein Inhaber gelöscht wird, in derselben Transaktion `user.forget_token_holder()` auf: Das widerruft die Tokens und schickt `TokenHolderDeleted`, damit Pakete, die auf Tokens aufbauen, etwa OAuth, entfernen, was sie für den Inhaber aufbewahren. Das Paket löscht Tokens 24 Stunden nach ihrem Ablauf, jeden Tag um 03:17 UTC mit `api-tokens:prune-expired`, das es selbst auf einem Runner einplant; setze `.keep_expired_for(3.days())` und `.prune_daily_at("02:30")` am Provider für andere Werte. `api-tokens:list` und `api-tokens:revoke-all` kennen nur Inhaber, die es gibt; ein Token eines gelöschten Inhabers widerrufst du früher mit `api-tokens:revoke <id>`.

Für viele Inhaber auf einmal gibt es zwei Funktionen, jede mit einer Abfrage, gleich wie viele Inhaber und Arten. Die Art jedes Inhabers kommt aus seinem `holder_kind()`, nie aus einer Zeichenkette; die Tokens einer anderen Art mit demselben Schlüssel bleiben also unberührt:

- `revoke_tokens_of(&holders)` widerruft all ihre Tokens und gibt zurück, wie viele es waren, etwa für die Konten, die ein Aufräumen löscht. Lade sie, bevor du sie löschst, oder lass sie dir vom `DELETE … RETURNING *` zurückgeben.
- `token_use_of(&holders)` sagt für jeden Inhaber, in ihrer Reihenfolge, wie viele Tokens er hat (`count`, abgelaufene mitgezählt) und wann eines zuletzt benutzt wurde (`last_used_at`), etwa für eine Seite mit Dienstkonten.

Jeder Inhaber ist ein Wert, den die Abfrage bindet, und Datenbanken begrenzen, wie viele eine Abfrage binden darf (65 535 bei PostgreSQL). Gib Zehntausende Inhaber in Teilen; mehr auf einmal scheitern mit dem Fehler der Datenbank und ändern nichts.

```rust,ignore
use laravel_rust_api_tokens::token_use_of;

let used = token_use_of(&accounts).await?;
for (account, used) in accounts.iter().zip(used) {
    // used.count, used.last_used_at
}
```

Ob ein Token alles darf, auch was die Anwendung später deklariert, sagt `token.has_every_ability()`. Frag das, statt selbst nach `*` in `abilities` zu suchen.

## 6. Einschalten

API-Tokens wirken, solange das Feature-Flag `api_tokens` an ist, und das ist es von Anfang an. Schalte es aus, und sie sind weg: Die Routen antworten mit 404, `menu()` liefert nichts, und kein Token meldet jemanden an. Die Prüfung läuft weiter und weist jedes Token mit `401` ab, auch die von MCP-Clients und über OAuth angemeldeten Agenten; sie lässt nie eine Anfrage ungeprüft durch. Die Tokens bleiben und wirken wieder, sobald es wieder an ist:

```rust,ignore
laravel::feature::deactivate(laravel_rust_api_tokens::management).await?;
```

`laravel_rust_api_tokens::menu().await?` nennt die Seite des Pakets für dein Menü, mit Label-Schlüssel, Link und Flag, und nichts, solange das Paket aus ist.

## Die Seite

Mit dem Feature `ui` kommt die Seite mit dem Crate. Führe `laravel api-tokens:ui` nach der Installation und nach jedem Update aus: Es schreibt sie nach `resources/js/pages/vendor/api-tokens` und `resources/js/vendor/api-tokens`, ersetzt, was eine frühere Version geschrieben hat, und Vite baut sie mit deinen eigenen Seiten. Checke die Dateien ein.

Der Befehl ersetzt und entfernt nur Dateien, die mit seiner Zeile `// Generated by laravel-rust-api-tokens …` beginnen. Eine eigene Datei dort, wo die Seite hinkommt, oder ein symbolischer Link auf dem Weg hält ihn an, bevor er etwas schreibt, mit einer Meldung, die den Pfad nennt.

Damit kein Update unbemerkt bleibt, ergänze einen Test:

```rust,ignore
#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_api_tokens::assert_ui_current("resources/js");
}
```

Die Seite importiert die shadcn/ui-Komponenten aus `@/components/ui` und bringt eigenen Seitenkopf und eigene Formularabschnitte mit. Ihre Liste zeichnet die Tabelle deiner Anwendung: Rendere die Seite in `ApiTokensUi` und gib ihr deine Tabelle.

```tsx
import { ApiTokensUi } from '@/vendor/api-tokens/ui';

<ApiTokensUi DataTable={DataTable}>{page}</ApiTokensUi>
```

`DataTable` nimmt `ApiTokensTableProps` aus derselben Datei. Die Seite braucht außerdem `react` 19 und `@inertiajs/react` 3.

Die Seite liest die Typen ihrer Props aus `@/wayfinder/pages`, die [laravel-rust-wayfinder](https://github.com/bastianhenneberg/laravel-rust-wayfinder) schreibt: Registriere dessen `WayfinderServiceProvider` und führe nach `laravel api-tokens:ui` `laravel wayfinder:generate` aus. Ein Token, das vor einer Änderung der Zugangsdaten seines Inhabers ausgestellt wurde, erscheint als abgelaufen, wie der Guard es abweist.

Ein neues Token wird einmal gezeigt, aus `flash.api_token` (`name`, `plain_text_token`), bis der Benutzer sagt, dass er es hat. Nach einer Änderung schickt das Paket einen Toast, `flash.toast`, dessen `message` ein Schlüssel seiner Texte ist, etwa `api-tokens.created`; die Texte der Toasts allein stehen in `@/vendor/api-tokens/toasts`, klein genug, um sie mit jeder Seite zu laden.

## Tokens benutzen

```rust,ignore
use laravel_rust_api_tokens::CurrentToken;

pub async fn index(user: Authenticated<User>, token: CurrentToken) -> laravel::Result<Json<Vec<Post>>> {
    if token.can(WRITE_POSTS) { /* ... */ }
    // ...
}

pub async fn logout(token: CurrentToken) -> laravel::Result<NoContent> {
    token.revoke().await?;

    Ok(NoContent)
}
```

`CurrentToken` ist das Token, mit dem die Anfrage kam; `current_token()` fragt überall in der Anfrage danach. Seine Id steht im Kontext der Anfrage als `api_token_id` und erreicht so deine Logs und die der Jobs, die die Anfrage startet. Das Token selbst bleibt bei der Anfrage: In einem Job aus der Warteschlange ist `current_token()` `None`, und was in den Kontext geschrieben wird, lässt keine Anfrage herein.

| Die Anfrage | Die Antwort |
| --- | --- |
| Kein Token | 401, `WWW-Authenticate: Bearer` |
| Ein Token, das falsch geformt, unbekannt, falsch, abgelaufen oder widerrufen ist, oder dessen Inhaber fehlt oder keine Tokens benutzen darf | 401, `WWW-Authenticate: Bearer error="invalid_token"` |
| Ein Token in der URL (`?access_token=`, oder `?token=` mit einem Token des Pakets) oder mehr als ein `Authorization`-Header | 400, `WWW-Authenticate: Bearer error="invalid_request"` |
| Ein Token ohne eine Fähigkeit, die die Route braucht | 403, `WWW-Authenticate: Bearer error="insufficient_scope", scope="…"` |
| Mehr als 30 falsche Tokens in einer Minute von einer Adresse, oder mehr Tokens gleichzeitig als `max_lookups_at_once` | 429, `Retry-After` |

Die Grenze von 30 falschen Tokens pro Minute zählt je Adresse, wie `request.ip()` sie liefert, eine IPv6-Adresse nach ihrem /64: Ein Anbieter gibt jedem Anschluss ein ganzes /64 (RFC 4291, RFC 6177), wer rät, kann also nicht für je 30 Versuche eine neue Adresse nehmen. Darüber bekommt jedes Token `429` mit `Retry-After`, ohne nachgeschlagen zu werden, auch funktionierende, und die Grenze gibt alle zwei Sekunden einen Versuch zurück. Jedes falsche Token zählt, auch eines, das über der Grenze nachgeschlagen wurde, weil es im selben Moment wie andere kam: Nach einem Schwall bleibt eine Adresse so lange gesperrt, wie ihre Fehlversuche verlangen, etwa zwei Sekunden für jeden über der Grenze. Ein Token mit falscher Form oder Prüfsumme scheitert, ohne nachgeschlagen zu werden, und zählt nicht; ein Client, der ein kaputtes Token schickt, sperrt also niemanden aus. Außerdem werden von einer Adresse höchstens 100 Tokens gleichzeitig nachgeschlagen: Weitere im selben Moment bekommen ebenfalls `429`, auch funktionierende. Ein funktionierendes Token gibt seinen Platz zurück, wenn es nachgeschlagen ist, auch wenn sein Client währenddessen geht; nur einer, der genau in dem Moment geht, in dem sein Platz genommen wird, lässt diesen Platz über die Minute zurückkommen wie ein falsches. Clients, die von einer Adresse parallel schicken, etwa Agenten hinter einem NAT, kommen also bis zu dieser Zahl durch. Ein falsches behält seinen Platz, und die Plätze kommen über die Minute zurück, gleichzeitig geschickte Rateversuche halten also nach etwa 100 Abfragen an. Hinter einem Load Balancer oder einem anderen Proxy sag dem Framework, welchen Proxys es trauen soll, sonst teilen sich alle Clients die Adresse des Proxys, und 30 falsche Tokens von irgendwem sperren alle aus:

```rust,ignore
.with_middleware(|middleware, _| {
    middleware.trust_proxies(["10.0.0.0/8"]); // die Netze deiner Proxys
})
```

Fähigkeiten sind Konstanten, also nennen Routen, Prüfungen und Code, der Tokens ausstellt, sie über ihren Typ: Eine falsch geschriebene Fähigkeit kompiliert nicht, und `Ability::new` lehnt schon beim Bauen einen Namen ab, der nicht aus 1 bis 64 Kleinbuchstaben, Ziffern und `:`, `.`, `_` oder `-` besteht. Was als Text ankommt, aus dem Formular, von einem JSON-Client oder der Konsole, geht über `abilities_named` und muss deklariert sein. Eine Route, die eine Fähigkeit braucht, die der Provider nicht kennt, scheitert mit 500 und nennt sie im Log (im Debug-Modus auch auf der Fehlerseite), statt die Route still für jedes Token zu sperren. Ein Token bekommt die Fähigkeiten, die sein Inhaber ihm gibt, oder mit `every_ability()` alle (gespeichert als `*`); das darf nur geben, wer jede deklarierte Fähigkeit geben darf. Das Token einer Anfrage hat nur die Fähigkeiten, die sein Inhaber noch geben darf: `token.can`, `RequireAbilities`, `CurrentToken` und `current_token()` sehen diese, `tokens()` und die Seite zeigen, was gegeben wurde. Ein Token mit allen Fähigkeiten behält `*`, solange sein Inhaber jede deklarierte Fähigkeit geben darf, und steht sonst für die, die er noch geben darf. Seine Benutzung wird höchstens einmal pro Minute in `last_used_at` vermerkt; ein Token zu lesen kostet so eine Abfrage für das Token, eine für seinen Inhaber, einen Platz in der Fehlversuch-Grenze im Cache samt Rückgabe und was `grantable` für seine Fähigkeiten fragt.

### Tokens für eine Ressource

Ein Autorisierungsserver wie [laravel-rust-oauth](https://github.com/bastianhenneberg/laravel-rust-oauth) stellt Tokens aus, die nur für eine Ressource gelten, etwa einen MCP-Endpunkt (RFC 8707), und eine Stunde:

```rust,ignore
let issued = user.create_token("Claude Code").abilities([READ_POSTS])
    .for_resource("https://example.com/mcp")
    .expires_in_minutes(60)
    .await?;

// in der Route, die diese Ressource ist
match laravel_rust_api_tokens::authenticate_for::<User>(&request, "https://example.com/mcp").await? {
    Ok(authentication) => { /* authentication.holder, authentication.token */ }
    Err(rejection) => return Err(rejection.into_error()), // 401 oder 400 mit WWW-Authenticate
}
```

Nur `authenticate_for` mit derselben Ressource lässt ein solches Token herein; der Guard und `authenticate` lehnen es ab, so öffnet es keine andere Route. Es zählt nicht zu `max_tokens_per_holder`: Sein Aussteller hat eigene Grenzen. Ein Token ohne Ressource, auch jedes vor 0.3 ausgestellte, gilt wie bisher auf jeder Route, die seine Fähigkeiten erlauben. `resource` an `ApiToken`, `TokenIssued` und `RevokedToken` unterscheidet beide.

## Umzug

Eine Anwendung, die eigene Tokens ausgestellt hat, `<Präfix>_<Id>_<Geheimnis>` mit einem SHA-256-Hash des Geheimnisses, zieht sie nach `api_tokens` um, setzt dabei `issued_without_checksum` auf true und schaltet `accept_tokens_without_checksum()` ein: Die alten Tokens funktionieren weiter, neue bekommen die Prüfsumme. Nur die markierten Zeilen dürfen ohne Prüfsumme kommen; ein Token, das das Paket ausgestellt hat, wird ohne seine Prüfsumme abgewiesen und zählt als Fehlversuch. Das ist eine Hilfe für den Umzug, kein zweites Format: Eine neue Anwendung lässt es aus. Jedes umgezogene Token braucht einen Ablauf; gib Tokens, die keinen hatten, einen, etwa ein Jahr ab dem Umzug, und sag es ihren Inhabern.

## Ereignisse

Ein ausgestelltes Token meldet `laravel_rust_api_tokens::events::TokenIssued` mit Besitzer, Kennung, Name, Fähigkeiten
und Ablauf. Ein Widerruf meldet `TokensRevoked` mit dem Besitzer sowie Kennung und Namen jedes Tokens, eines je
Besitzer, der welche hatte: von der Seite, aus der Konsole, aus `ApiToken::revoke`, `revoke_tokens`, `revoke_tokens_of`
und `revoke_tokens_held_by` gleichermaßen. Keines trägt das Geheimnis oder seinen Hash. Beide kommen in der Transaktion,
die die Tokens ausstellt oder löscht: Höre mit `#[listener(at_dispatch)]` darauf, um in ihr zu handeln, etwa um einen
Eintrag ins Änderungsprotokoll zu schreiben, der mit der Änderung bleibt oder geht. Wer gehandelt hat, sagen sie nicht:
Der Listener läuft in der Anfrage, dem Befehl oder dem Job, der es tat, und liest es von dort. `prune_expired` löscht
abgelaufene Tokens, widerruft damit nichts und meldet nichts. `ApiToken::revoke` löscht sein Token als Model, ein
Listener auf `laravel::model::Deleted<ApiToken>` erfährt also auch davon; die Wege, die mehrere Tokens widerrufen,
löschen per Abfrage und melden sie nur über `TokensRevoked`.
`forget_token_holder` meldet nach seinem `TokensRevoked` `TokenHolderDeleted` mit Art und Schlüssel des Inhabers, auch
für einen Inhaber ohne Tokens, damit geht, was auf Tokens aufbaut und sie überdauert, mit dem Inhaber.

`IssuingLimitReached` nennt den Inhaber, dessen Versuche, ein Token mit Passwort auszustellen, aufgebraucht sind: 20 auf
einmal, danach gibt die Stunde alle drei Minuten einen zurück. Jemand mit seiner Sitzung rät womöglich sein Passwort. Es
kommt höchstens einmal pro Stunde, wie oft ein zurückgegebener Versuch auch wieder aufgebraucht wird; ein Listener sagt
es dem Benutzer, etwa per Mail, und kann die Adresse der Sitzung aus ihrer Anfrage nennen. Die Versuche zählen je Konto,
bevor das Passwort geprüft wird, mit Absicht: Raten von vielen Adressen hört auf Dauer trotzdem bei 20 pro Stunde auf.
Der Preis ist, dass wer eine Sitzung des Kontos hat, den Benutzer am Ausstellen hindern kann, solange er jeden
zurückgegebenen Versuch aufbraucht. Die Sitzung selbst und alles andere arbeiten weiter.

## Auf Tokens aufbauen

Ein Paket oder eine Anwendung, die etwas je Token-Inhaber speichert, nennt den Inhaber mit `Holder`: seine Art und
seinen Schlüssel, wie Tokens sie speichern, geschrieben `user:5`. `Holder::of(&user)` nimmt ihn von jedem
`HasApiTokens`, `token.holder()` von einem Token, `"user:5".parse()` liest ihn zurück, und er wird als dieser Text
serialisiert und deserialisiert, etwa in einer Sitzung. `holder.find::<User>()` sucht den Inhaber wieder und findet nur
einen, der sagt, dass er von dieser Art mit diesem Schlüssel ist. `revoke_tokens_held_by(&holder)` widerruft seine
Tokens. Die Pakete für MCP,
OAuth und das Audit-Log nehmen genau diesen Typ, ein Inhaber bedeutet also in jedem dasselbe. Ein eigenes Geheimnis,
etwa ein Code, wird als `SecretHash::of(&secret)` gespeichert, ein Spaltentyp wie bei `ApiToken`, und mit `matches`
geprüft, das gleich lange braucht, egal wie viel eines Rateversuchs stimmte.

## Die Routen

| Methode | Pfad | Mit `ui` | Als JSON |
| --- | --- | --- | --- |
| GET | `/api-tokens` | die Seite | die Tokens des Benutzers, neueste zuerst |
| POST | `/api-tokens` | zurück zur Seite | 201 mit dem Token und `plain_text_token`, `Cache-Control: no-store` |
| DELETE | `/api-tokens/{api_token}` | zurück zur Seite | 204 |
| DELETE | `/api-tokens` | zurück zur Seite | 204, jedes Token des Benutzers widerrufen |

`POST` nimmt `name`, `abilities`, `expires_in_days` und `current_password`, höchstens 6-mal pro Minute je Konto und über die Stunde 20-mal auf einmal, danach einmal alle drei Minuten. Ein Versuch darüber scheitert unter `name` mit `ISSUING_THROTTLED`, das sagt, wie viele Sekunden zu warten sind: Die Seite zeigt es beim Namen, ein JSON-Client bekommt es mit 429 und `Retry-After`. Ein Client, der JSON verlangt (`Accept: application/json`), bekommt immer JSON. Fehler kommen als 422 mit den Meldungen je Feld: `TOO_MANY_TOKENS`, `UNKNOWN_ABILITY`, `ABILITY_NOT_GRANTABLE` und `LIFETIME_OUT_OF_RANGE`. Das Token eines anderen Benutzers antwortet mit 404.

## Konsole

| Befehl | Was er tut |
| --- | --- |
| `laravel api-tokens:issue <holder> <name> [--ability …] [--days …] [--kind …]` | Stellt ein Token aus und zeigt es einmal. |
| `laravel api-tokens:list <holder> [--kind …]` | Listet die Tokens eines Inhabers. |
| `laravel api-tokens:revoke <id>` | Widerruft ein Token. |
| `laravel api-tokens:revoke-all <holder> [--kind …]` | Widerruft jedes Token eines Inhabers. |
| `laravel api-tokens:prune-expired [--hours 24]` | Löscht Tokens, die länger abgelaufen sind, als der Provider sie hält, oder als `--hours`; das Paket plant ihn täglich ein. |
| `laravel api-tokens:ui` | Schreibt die Seite nach `resources/js` (mit `ui`). |

Die Konsole handelt als Betreiber, der jede deklarierte Fähigkeit geben darf, etwa für das Token eines Deployments.

## Ohne Inertia

Lass das Feature `ui` aus: Dieselben Routen antworten einem eigenen Client mit JSON (siehe [Die Routen](#die-routen)), und die Rust-Funktionen bedienen eigene Seiten. Drei Handler mit schlichten HTML-Views, `resources/views/api_tokens/index.html` und `created.html`:

```rust,ignore
use laravel::auth::Auth;
use laravel::http::header::CACHE_CONTROL;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel::view::{View, data, view};
use laravel_rust_api_tokens::tokens::TokenForm;
use laravel_rust_api_tokens::{ApiToken, HasApiTokens};

pub async fn index(auth: Auth<User>) -> laravel::Result<View> {
    let me = auth.user().await?.or_abort(401)?;
    let tokens = me.tokens().await?;

    Ok(view("api_tokens.index", data! { tokens }))
}

// `TokenForm` verlangt das Passwort des Benutzers, wie die Route des Pakets.
pub async fn store(auth: Auth<User>, input: ValidRequest<TokenForm>) -> laravel::Result<Response> {
    let me = auth.user().await?.or_abort(401)?;
    let (form, _) = input.into_parts();
    let mut pending = me.create_token(form.name).abilities_named(form.abilities.unwrap_or_default());
    if let Some(days) = form.expires_in_days {
        pending = pending.expires_in_days(days);
    }
    let issued = pending.await?;

    // Das einzige Mal, dass das ganze Token zu sehen ist; kein Cache darf die Seite behalten.
    Ok(view("api_tokens.created", data! { plain_text_token => issued.plain_text_token.expose() })
        .into_response()
        .with_header(CACHE_CONTROL, "no-store"))
}

pub async fn destroy(auth: Auth<User>, api_token: ApiToken) -> laravel::Result<Redirect> {
    let me = auth.user().await?.or_abort(401)?;
    laravel::abort_unless(api_token.is_held_by(&me), 404)?;
    api_token.revoke().await?;

    Ok(Redirect::to("/settings/api-tokens"))
}
```

Eine Route, die `ApiToken` bindet, nennt ihren Parameter `{api_token}`. `me.revoke_tokens()` widerruft alle auf einmal.

Setze `IssuingLimit` vor die Route, die ausstellt, wie das Paket vor seine eigene: Sie zählt jeden Versuch, bevor das Passwort geprüft wird, mit den Grenzen von `POST /api-tokens`, sodass gleichzeitig ankommende Rateversuche nicht alle durchrutschen.

```rust,ignore
use laravel_rust_api_tokens::IssuingLimit;

route.post("/settings/api-tokens", api_tokens::store).middleware(IssuingLimit);
```

Jeder Versuch zählt, auch einer, der am Passwort oder an der Eingabe scheitert, etwa an einem zu langen Namen. Ein Token, das eine Anfrage ohne sie ausstellt, etwa über laravel-rust-mcp-access, zählt genauso beim Ausstellen, jedes Token für sich: Eine Anfrage, die sieben auf einmal für einen Inhaber ausstellt, bekommt das siebte abgelehnt. Eine Anfrage, die `IssuingLimit` gezählt hat, stellt so viele aus, wie sie will. Ausstellen außerhalb einer Anfrage, in einem Job, einem Seeder, einem Konsolenbefehl oder einem Test ohne Anfrage, zählt nicht, ebenso wenig ein Token für eine Ressource, deren Aussteller eigene Grenzen hat.

Die Versuche zählen beim Inhaber des Tokens, nicht bei dem, der es ausstellt. Wer Tokens für jemand anderen ausstellt, etwa Administratoren für ein Dienstkonto, teilt sich dessen Versuche: Sechs in einer Minute von einem Administrator halten die anderen davon ab, für dieses Konto auszustellen, bis die Minute vorbei ist.

Über den Grenzen brauchst du nichts Eigenes: Ein Formular geht mit `ISSUING_THROTTLED` unter `name` zurück, das sagt, wie viele Sekunden zu warten sind („1 Sekunde“ mit `ISSUING_THROTTLED_ONE_SECOND`), übersetzt wie die anderen Meldungen des Pakets, und ein JSON-Client bekommt dieselbe Meldung mit `429` und `Retry-After`. Ein eigenes Formular zeigt sie dort, wo es die Fehler des Token-Namens zeigt.

## Testen

`acting_as` meldet einen Benutzer ohne Token an. Der Guard lässt die Anfrage also durch, aber `CurrentToken` und `RequireAbilities` finden kein Token und antworten mit 401. Teste Token-Routen mit einem echten Token:

```rust,ignore
let token = user.create_token("test").abilities([READ_POSTS]).await?.plain_text_token.expose().to_owned();

app.get("/api/posts").token(&token).await.assert_ok();
```

## Übersetzungen

Die Fehler des Pakets sind englische Sätze. `MESSAGES` listet jeden davon unter einem Namen mit dem Präfix des Pakets, etwa `api_tokens_too_many_tokens`: Übersetze sie unter `validation.<name>` nach diesen Namen, nicht nach ihrem Text, dann behält eine umformulierte Meldung ihre Übersetzung. Deine Übersetzungen können die Liste übernehmen statt einer Kopie, und ein Test von dir bemerkt eine Meldung, die ein Update dazubringt. Eine Übersetzung behält Platzhalter wie `:seconds`, die die Meldung füllt. Für `lang/de/validation.json`:

```json
{
    "api_tokens_unauthenticated": "Nicht angemeldet.",
    "api_tokens_token_in_url": "Schicke das Token im Authorization-Header, nicht in der URL.",
    "api_tokens_several_tokens": "Schicke genau einen Authorization-Header.",
    "api_tokens_missing_ability": "Das Token darf das nicht.",
    "api_tokens_too_many_tokens": "Es gibt schon so viele Tokens wie erlaubt. Widerrufe zuerst eines.",
    "api_tokens_issuing_throttled": "Zu viele Versuche, ein Token auszustellen. Bitte versuche es in :seconds Sekunden erneut.",
    "api_tokens_issuing_throttled_one_second": "Zu viele Versuche, ein Token auszustellen. Bitte versuche es in 1 Sekunde erneut.",
    "api_tokens_unknown_ability": "Diese Fähigkeit gibt es nicht.",
    "api_tokens_ability_not_grantable": "Du darfst einem Token diese Fähigkeit nicht geben.",
    "api_tokens_lifetime_out_of_range": "Wähle eine Laufzeit, die die Anwendung erlaubt."
}
```

## Aktualisieren

Führe nach `cargo update` mit `ui` `laravel api-tokens:ui` aus, damit die Seite in `resources/js` zur neuen Version passt; `assert_ui_current` schlägt fehl, bis du es tust. Eine neue Minor-Version kann ändern, was dein Code benutzt: Das [CHANGELOG](https://github.com/bastianhenneberg/laravel-rust-api-tokens/blob/main/CHANGELOG.md) sagt unter **Upgrading**, was zu tun ist.

## Grenzen

- **Keine Cookies.** Tokens sind für Programme und Geräte; eine eigene Single-Page-Anwendung meldet sich über die Session an.
- **Eine Art Inhaber je Guard.** Eine Route nimmt die Tokens einer Art Inhaber an.
- **Die Grenze für die Tokens eines Inhabers hält je Datenbank.** Gezählt und gespeichert wird in einer Transaktion, unter einem Advisory Lock für den Inhaber auf PostgreSQL und einer Sperre auf seine Tokens und die Lücke dahinter auf MySQL und MariaDB; SQLite schreibt eine Transaktion nach der anderen, und gleichzeitiges Ausstellen kann dort mit einem Datenbankfehler scheitern, statt zu warten. Auf MySQL und MariaDB braucht diese Lückensperre die Standard-Isolationsstufe `REPEATABLE READ`; auf PostgreSQL braucht der Advisory Lock dessen Standard, `READ COMMITTED`: Unter `REPEATABLE READ` zählt die Abfrage den Stand von vor der Sperre und es kommen mehr Tokens als die Grenze durch, unter `SERIALIZABLE` hält die Grenze, aber gleichzeitiges Ausstellen scheitert mit einem Serverfehler.
- **An den Rate-Limiter des Frameworks gebunden.** Die Grenze für gleichzeitige Abfragen nimmt und gibt Plätze mit `Bucket` aus `laravel-rust-cache`, das das Framework mitbringt, aber nicht re-exportiert. Das Paket verlangt dieselbe Version wie `laravel-rust`, es ist also die Kopie des Frameworks und zählt im Standard-Cache der Anwendung; geprüft wird das mit jeder Version des Frameworks. Falsche Tokens zählen mit `laravel::rate_limit`, das seine 30 Versuche auf einmal erlaubt und dann alle zwei Sekunden einen zurückgibt. Mit dem Datenbank-Cache kosten gleichzeitige Tokens einer Adresse jedes rund 50 Cache-Abfragen und bis zu rund 200, wenn Hunderte zusammen kommen, weil sich die Plätze, die sie nehmen und zurückgeben, gegenseitig verändern; ein Token, dessen Platz oder Fehlversuch deshalb nicht gezählt werden kann, bekommt `429` mit `Retry-After: 1`.

## Entwickeln

```sh
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-features --locked             # gegen die Datenbank unter DATABASE_URL: postgres://, mysql://, mariadb:// oder sqlite://
cargo test --no-default-features --locked      # nur der Kern
cargo deny check
scripts/rust-like-ci.sh                        # die Rust-Jobs der CI mit deren Rust-Version, in Docker, mit eigenem PostgreSQL, MySQL, MariaDB und SQLite
npm ci && npm run types:check && npm run check && npm test   # die Seite, gegen Platzhalter für shadcn/ui
```

## Lizenz

MIT. Siehe `LICENSE`.
