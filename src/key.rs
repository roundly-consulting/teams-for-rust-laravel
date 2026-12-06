//! The team key: `TEAMS_PRIMARY_KEY_TYPE` decides whether `teams.id` (and every column pointing
//! at a team) is an auto-increment integer, a UUID or a ULID, so the key type is chosen at run
//! time, as PHP's `HasConfigurableKey` does.

use std::fmt;
use std::str::FromStr;

use laravel::db::{AnyRow, Decode, Value};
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
    fn decode(row: &AnyRow, index: usize) -> laravel::Result<Self> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
