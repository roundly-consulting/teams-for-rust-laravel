//! The team key: `TEAMS_PRIMARY_KEY_TYPE` decides whether `teams.id` (and every column pointing
//! at a team) is an auto-increment integer, a UUID or a ULID, so the key type is chosen at run
//! time, as PHP's `HasConfigurableKey` does.

use std::fmt;
use std::str::FromStr;

use laravel::db::{Decode, Row, Value};
use laravel::model::{KeySource, ModelKey};
use laravel::str::Uuid;
use package_toolkit_for_rust_laravel::reference::RefKey;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::config::TeamsConfig;

/// The key type of the teams table (`TEAMS_PRIMARY_KEY_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyType {
    /// Auto-increment integers (the default).
    BigInt,
    /// Time-ordered UUIDs (v7).
    Uuid,
    /// Lowercase ULIDs.
    Ulid,
}

impl KeyType {
    /// The setting's value: `bigint`, `uuid` or `ulid`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BigInt => "bigint",
            Self::Uuid => "uuid",
            Self::Ulid => "ulid",
        }
    }

    /// Reads a setting's value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "bigint" => Some(Self::BigInt),
            "uuid" => Some(Self::Uuid),
            "ulid" => Some(Self::Ulid),
            _ => None,
        }
    }

    /// The configured key type of the teams table.
    #[must_use]
    pub fn configured() -> Self {
        TeamsConfig::current().primary_key_type()
    }
}

impl fmt::Display for KeyType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A team's key: an integer, a UUID or a ULID (stored lowercase, as PHP's `HasUlids` writes it).
///
/// Built from text with [`TeamId::from_str`], which reads a canonical integer (`7`, never `07`)
/// as an integer key, a UUID in any case as a UUID, and anything else as a lowercase string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TeamId {
    /// An auto-increment key.
    Int(i64),
    /// A UUID key.
    Uuid(Uuid),
    /// A ULID (or other string) key.
    Text(String),
}

impl TeamId {
    /// A new key of the configured type, or `None` on `bigint` (the database assigns those).
    #[must_use]
    pub fn generate() -> Option<Self> {
        match KeyType::configured() {
            KeyType::BigInt => None,
            KeyType::Uuid => Some(Self::Uuid(laravel::str::uuid7())),
            KeyType::Ulid => Some(Self::Text(laravel::str::ulid().to_string().to_ascii_lowercase())),
        }
    }

    /// `value` as a key of `kind`, or `None` when a key column of that type can't hold it (PHP's
    /// route binding): a canonical integer for `bigint`, a UUID for `uuid`, a 26-character
    /// Crockford ULID for `ulid`. Asked anyway, PostgreSQL refuses the query outright.
    #[must_use]
    pub fn parse_as(value: &str, kind: KeyType) -> Option<Self> {
        let parsed: Self = value.parse().ok()?;
        match (kind, parsed) {
            (KeyType::BigInt, parsed @ Self::Int(_)) | (KeyType::Uuid, parsed @ Self::Uuid(_)) => Some(parsed),
            (KeyType::Ulid, Self::Text(text)) if is_ulid(&text) => Some(Self::Text(text)),
            _ => None,
        }
    }

    /// The integer key, for the sibling packages that store team owners as bigint columns.
    #[must_use]
    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(id) => Some(*id),
            Self::Uuid(_) | Self::Text(_) => None,
        }
    }

    /// The key as the database stores it in a text column (and as PHP prints it).
    #[must_use]
    pub fn to_text(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for TeamId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(id) => write!(formatter, "{id}"),
            Self::Uuid(id) => write!(formatter, "{}", id.hyphenated()),
            Self::Text(id) => formatter.write_str(id),
        }
    }
}

/// A key that isn't valid for a team: blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTeamId;

impl fmt::Display for InvalidTeamId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a team key may not be blank")
    }
}

impl std::error::Error for InvalidTeamId {}

/// A ULID as Symfony's `Ulid::isValid` reads one: 26 Crockford base32 characters, any case,
/// the first at most `7` (the value fits 128 bits).
fn is_ulid(text: &str) -> bool {
    const ALPHABET: &str = "0123456789abcdefghjkmnpqrstvwxyz";
    text.len() == 26
        && text
            .as_bytes()
            .first()
            .is_some_and(|first| (b'0'..=b'7').contains(first))
        && text.chars().all(|c| ALPHABET.contains(c.to_ascii_lowercase()))
}

impl FromStr for TeamId {
    type Err = InvalidTeamId;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty() {
            return Err(InvalidTeamId);
        }
        if let Some(id) = package_toolkit_for_rust_laravel::reference::parse_int_key(value) {
            return Ok(Self::Int(id));
        }
        if value.len() == 36
            && let Ok(id) = value.parse::<Uuid>()
        {
            return Ok(Self::Uuid(id));
        }
        Ok(Self::Text(value.to_ascii_lowercase()))
    }
}

impl From<i64> for TeamId {
    fn from(id: i64) -> Self {
        Self::Int(id)
    }
}

impl From<Uuid> for TeamId {
    fn from(id: Uuid) -> Self {
        Self::Uuid(id)
    }
}

impl From<TeamId> for RefKey {
    fn from(id: TeamId) -> Self {
        match id {
            TeamId::Int(id) => Self::Int(id),
            other => Self::String(other.to_string()),
        }
    }
}

impl From<&TeamId> for RefKey {
    fn from(id: &TeamId) -> Self {
        id.clone().into()
    }
}

impl From<TeamId> for Value<'_> {
    fn from(id: TeamId) -> Self {
        match id {
            TeamId::Int(id) => Value::BigInteger(Some(id)),
            TeamId::Uuid(id) => Value::Uuid(Some(id)),
            TeamId::Text(id) => Value::Text(Some(id.into())),
        }
    }
}

impl From<&TeamId> for Value<'_> {
    fn from(id: &TeamId) -> Self {
        id.clone().into()
    }
}

impl From<&&TeamId> for Value<'_> {
    fn from(id: &&TeamId) -> Self {
        (*id).clone().into()
    }
}

impl laravel::db::Nullable for TeamId {
    fn null() -> Value<'static> {
        match KeyType::configured() {
            KeyType::BigInt => Value::BigInteger(None),
            KeyType::Uuid => Value::Uuid(None),
            KeyType::Ulid => Value::Text(None),
        }
    }
}

impl laravel::url::RouteParam for TeamId {
    fn to_route_param(&self) -> String {
        self.to_string()
    }
}

impl Decode for TeamId {
    fn decode(row: &Row, index: usize) -> laravel::Result<Self> {
        if let Ok(id) = i64::decode(row, index) {
            return Ok(Self::Int(id));
        }
        let text = String::decode(row, index)?;
        // `from_str` only fails on a blank key, which no team row holds.
        Ok(text.parse().unwrap_or(Self::Text(text)))
    }
}

impl ModelKey for TeamId {
    // PostgreSQL's `uuid` has no `max`/`min`.
    const AGGREGATES: bool = false;

    fn source() -> KeySource<Self> {
        Self::generate().map_or(KeySource::Database, KeySource::Generated)
    }
}

impl Serialize for TeamId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Int(id) => serializer.serialize_i64(*id),
            other => serializer.collect_str(other),
        }
    }
}

impl<'de> Deserialize<'de> for TeamId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;

        impl Visitor<'_> for KeyVisitor {
            type Value = TeamId;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an integer or a non-empty string team key")
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<TeamId, E> {
                Ok(TeamId::Int(value))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<TeamId, E> {
                i64::try_from(value).map(TeamId::Int).map_err(E::custom)
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<TeamId, E> {
                value.parse().map_err(E::custom)
            }
        }

        deserializer.deserialize_any(KeyVisitor)
    }
}

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

#[cfg(all(feature = "ulid-ids", feature = "uuid-ids"))]
compile_error!("enable one of the `ulid-ids` and `uuid-ids` features, not both");

/// A host model's key (a member, owner, inviter, requester or responder) as the `*_id` morph
/// columns store it: an integer, or a ULID / UUID with the `ulid-keys` / `uuid-keys` feature
/// (`TEAMS_KEY_TYPE`). Chosen at build time, because a model's field types can't follow runtime
/// config.
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type HostKey = i64;
/// A host model's key (the `ulid-keys` feature): the framework's `Ulid`, bound, stored and printed
/// lower case, as PHP's `HasUlids` writes it.
#[cfg(feature = "ulid-keys")]
pub type HostKey = laravel::str::Ulid;
/// A host model's key (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type HostKey = laravel::str::Uuid;

/// The key factories give a host reference when told none: `1`, or the nil UUID / ULID.
#[must_use]
pub(crate) fn first_host_key() -> HostKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        1
    }
    #[cfg(feature = "uuid-keys")]
    {
        HostKey::default()
    }
    #[cfg(feature = "ulid-keys")]
    {
        package_toolkit_for_rust_laravel::ulid::nil()
    }
}

/// The all-zero host key (`0`, the nil UUID or ULID) a factory stores for a reference whose key
/// this build can't hold. `Ulid` has no `Default`.
#[must_use]
pub(crate) fn zero_host_key() -> HostKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        0
    }
    #[cfg(feature = "uuid-keys")]
    {
        HostKey::default()
    }
    #[cfg(feature = "ulid-keys")]
    {
        package_toolkit_for_rust_laravel::ulid::nil()
    }
}

/// The host key type this build stores (`bigint`, `ulid` or `uuid`): what `TEAMS_KEY_TYPE` must
/// say.
#[must_use]
pub const fn host_key_type() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ulid"
    } else if cfg!(feature = "uuid-keys") {
        "uuid"
    } else {
        "bigint"
    }
}

/// The host key type in an error message: `integer`, `UUID` or `ULID`.
#[must_use]
pub(crate) const fn described_host_key() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ULID"
    } else if cfg!(feature = "uuid-keys") {
        "UUID"
    } else {
        "integer"
    }
}

/// The team key type the sibling crates (options, contacts, the permissions scopes) store in
/// this build: `bigint`, or `uuid` / `ulid` with the `uuid-ids` / `ulid-ids` feature. Without one
/// of those, `TEAMS_PRIMARY_KEY_TYPE` may be anything; with one, it must say the same.
#[must_use]
pub const fn sibling_team_key_type() -> &'static str {
    if cfg!(feature = "ulid-ids") {
        "ulid"
    } else if cfg!(feature = "uuid-ids") {
        "uuid"
    } else {
        "bigint"
    }
}

/// `key` as this build's host key, only in a canonical spelling, so one row never answers to many
/// keys: an integer as `5` or `"5"` (never `"05"`, `"+5"` or `" 5"`), a UUID in its lowercase
/// hyphenated form, a ULID in its 26 characters all lower case (as it is stored, PHP's `HasUlids`
/// spelling) or all upper case, never mixed.
#[must_use]
pub(crate) fn parse_host_key(key: &RefKey) -> Option<HostKey> {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        key.as_int()
    }
    #[cfg(feature = "uuid-keys")]
    {
        match key {
            RefKey::String(text) => text.parse::<HostKey>().ok().filter(|id| id.to_string() == *text),
            RefKey::Int(_) => None,
        }
    }
    #[cfg(feature = "ulid-keys")]
    {
        // All lower or all upper case: `Ulid`'s own `FromStr` reads mixed case too.
        match key {
            RefKey::String(text) => package_toolkit_for_rust_laravel::ulid::parse_one_case(text),
            RefKey::Int(_) => None,
        }
    }
}

/// A stored host key as the reference key a model carries.
#[must_use]
#[allow(clippy::trivially_copy_pass_by_ref)] // `Copy` only under the default (integer) build
pub(crate) fn host_ref_key(id: &HostKey) -> RefKey {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        RefKey::Int(*id)
    }
    #[cfg(any(feature = "ulid-keys", feature = "uuid-keys"))]
    {
        RefKey::String(id.to_string())
    }
}

/// `team`'s key as the sibling crates store a team owner in this build ([`sibling_team_key_type`]),
/// or `None` when they can't hold it: an integer team in the default build, a UUID team with
/// `uuid-ids`, a ULID team (lower case, as the siblings and the teams table store ULIDs) with
/// `ulid-ids`.
#[must_use]
pub(crate) fn sibling_team_key(team: &TeamId) -> Option<RefKey> {
    match (sibling_team_key_type(), team) {
        ("bigint", TeamId::Int(id)) => Some(RefKey::Int(*id)),
        ("uuid", TeamId::Uuid(id)) => Some(RefKey::String(id.hyphenated().to_string())),
        ("ulid", TeamId::Text(text)) if is_ulid(text) => Some(RefKey::String(text.to_ascii_lowercase())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    #[test]
    fn integer_host_keys_are_canonical() {
        assert_eq!(parse_host_key(&RefKey::Int(7)), Some(7));
        assert_eq!(parse_host_key(&RefKey::String("7".into())), Some(7));
        for spelling in ["05", "+5", " 5", "abc", "9223372036854775808"] {
            assert_eq!(parse_host_key(&RefKey::String(spelling.into())), None, "{spelling}");
        }
        assert_eq!(host_ref_key(&9), RefKey::Int(9));
        assert_eq!((host_key_type(), described_host_key()), ("bigint", "integer"));
    }

    #[cfg(feature = "uuid-keys")]
    #[test]
    fn uuid_host_keys_are_canonical() {
        let spelled = "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192";
        let parsed = parse_host_key(&RefKey::String(spelled.into()));
        assert_eq!(parsed.map(|id| id.to_string()).as_deref(), Some(spelled));
        assert_eq!(parse_host_key(&RefKey::String(spelled.to_uppercase())), None);
        assert_eq!(parse_host_key(&RefKey::Int(5)), None);
        assert_eq!(parsed.map(|id| host_ref_key(&id)), Some(RefKey::String(spelled.into())));
        assert_eq!((host_key_type(), described_host_key()), ("uuid", "UUID"));
    }

    #[cfg(feature = "ulid-keys")]
    #[test]
    fn ulid_host_keys_are_canonical() {
        let spelled = "01hzy3m5q8v2n4k6r9t0w1x2y3";
        let parsed = parse_host_key(&RefKey::String(spelled.into()));
        assert_eq!(parsed.map(|id| id.to_string()).as_deref(), Some(spelled));
        assert_eq!(parse_host_key(&RefKey::String(spelled.to_uppercase())), parsed);
        assert_eq!(
            parse_host_key(&RefKey::String("01HZY3M5Q8V2N4K6R9T0W1x2y3".into())),
            None
        );
        assert_eq!(parse_host_key(&RefKey::Int(5)), None);
        assert_eq!(parsed.map(|id| host_ref_key(&id)), Some(RefKey::String(spelled.into())));
        assert_eq!((host_key_type(), described_host_key()), ("ulid", "ULID"));
    }

    #[test]
    fn sibling_team_keys_follow_the_build() {
        let uuid_team: TeamId = "0191f8b0-0000-7000-8000-000000000001".parse().unwrap_or(TeamId::Int(0));
        let ulid_team_key = TeamId::Text("01j9zq0v3c8y9xg3c2w1h4t6kb".to_owned());
        let int = TeamId::Int(7);
        match sibling_team_key_type() {
            "uuid" => {
                assert_eq!(
                    sibling_team_key(&uuid_team),
                    Some(RefKey::String("0191f8b0-0000-7000-8000-000000000001".into()))
                );
                assert_eq!((sibling_team_key(&int), sibling_team_key(&ulid_team_key)), (None, None));
            }
            "ulid" => {
                assert_eq!(
                    sibling_team_key(&ulid_team_key),
                    Some(RefKey::String("01j9zq0v3c8y9xg3c2w1h4t6kb".into()))
                );
                assert_eq!((sibling_team_key(&int), sibling_team_key(&uuid_team)), (None, None));
                assert_eq!(sibling_team_key(&TeamId::Text("abc".into())), None);
            }
            _ => {
                assert_eq!(sibling_team_key(&int), Some(RefKey::Int(7)));
                assert_eq!(
                    (sibling_team_key(&uuid_team), sibling_team_key(&ulid_team_key)),
                    (None, None)
                );
            }
        }
    }

    #[test]
    fn text_keys_read_canonically() {
        assert_eq!("7".parse::<TeamId>(), Ok(TeamId::Int(7)));
        assert_eq!(
            "07".parse::<TeamId>(),
            Ok(TeamId::Text("07".to_owned())),
            "a non-canonical integer is no integer key"
        );
        assert_eq!(
            "01J9ZQ0V3C8Y9XG3C2W1H4T6KB".parse::<TeamId>(),
            Ok(TeamId::Text("01j9zq0v3c8y9xg3c2w1h4t6kb".to_owned()))
        );
        let uuid = "0191F8B0-0000-7000-8000-000000000001".parse::<TeamId>();
        assert!(matches!(uuid, Ok(TeamId::Uuid(_))));
        assert_eq!(
            uuid.map(|id| id.to_string()),
            Ok("0191f8b0-0000-7000-8000-000000000001".to_owned())
        );
        assert!("".parse::<TeamId>().is_err());
    }

    #[test]
    fn keys_serialize_as_php_stores_them() -> serde_json::Result<()> {
        assert_eq!(serde_json::to_string(&TeamId::Int(7))?, "7");
        assert_eq!(serde_json::to_string(&TeamId::Text("ab".to_owned()))?, "\"ab\"");
        assert_eq!(serde_json::from_str::<TeamId>("9")?, TeamId::Int(9));
        assert_eq!(serde_json::from_str::<TeamId>("\"9\"")?, TeamId::Int(9));
        assert!(serde_json::from_str::<TeamId>("\"\"").is_err());
        assert_eq!(RefKey::from(TeamId::Int(3)), RefKey::Int(3));
        Ok(())
    }
}
