//! The doctor's key-type check.

use laravel::db;
use laravel::model::Model;

use crate::data::{TeamKeyColumn, TeamKeyReport};
use crate::error::TeamsError;
use crate::key::KeyType;
use crate::models::Team;
use crate::scoping::scoped_models;

/// Whether every column holding a team key (`teams.id`, `teams.parent_id`, the package's
/// `team_id` columns and every registered scoped model's team column) can hold the
/// `TEAMS_PRIMARY_KEY_TYPE` key (PHP `InspectTeamKeysAction`, `laravel teams:doctor`).
#[derive(Debug, Clone, Copy, Default)]
pub struct InspectTeamKeys;

impl InspectTeamKeys {
    /// Runs it.
    ///
    /// # Errors
    ///
    /// When the schema can't be read.
    pub async fn execute(&self) -> Result<TeamKeyReport, TeamsError> {
        let expected = KeyType::configured();
        let mut targets: Vec<(String, String)> = [
            ("teams", "id"),
            ("teams", "parent_id"),
            ("team_invites", "team_id"),
            ("team_members", "team_id"),
            ("team_join_requests", "team_id"),
            ("team_role_overrides", "team_id"),
        ]
        .iter()
        .map(|(table, column)| ((*table).to_owned(), (*column).to_owned()))
        .collect();
        for model in scoped_models().await {
            targets.push((model.table.to_owned(), model.column.to_owned()));
        }
        let mut columns = Vec::new();
        for (table, column) in targets {
            columns.push(inspect(&table, &column, expected).await?);
        }
        Ok(TeamKeyReport {
            setting: expected,
            model: Team::META.morph.to_owned(),
            model_key_type: expected,
            columns,
        })
    }
}

async fn inspect(table: &str, column: &str, expected: KeyType) -> Result<TeamKeyColumn, TeamsError> {
    let connection = db::default_connection()?;
    let found = if connection.schema().has_table(table).await? {
        connection
            .schema()
            .columns(table)
            .await?
            .into_iter()
            .find(|candidate| candidate.name == column)
    } else {
        None
    };
    Ok(match found {
        None => TeamKeyColumn {
            table: table.to_owned(),
            column: column.to_owned(),
            r#type: None,
            matches: true,
        },
        Some(found) => TeamKeyColumn {
            table: table.to_owned(),
            column: column.to_owned(),
            matches: holds(expected, &found.type_name),
            r#type: Some(found.type_name),
        },
    })
}

/// Whether a column of `type_name` (`varchar(36)`, `bigint`, `uuid`, …) holds a key of
/// `expected` (PHP `ColumnKeyType::holds`).
pub(crate) fn holds(expected: KeyType, type_name: &str) -> bool {
    let full = type_name.to_lowercase();
    let base = full.split('(').next().unwrap_or_default().trim().to_owned();
    if base.contains("int") {
        return expected == KeyType::BigInt;
    }
    if base == "uuid" {
        return expected == KeyType::Uuid;
    }
    let strings = [
        "char",
        "bpchar",
        "character",
        "varchar",
        "character varying",
        "nchar",
        "nvarchar",
        "text",
        "binary",
        "varbinary",
    ];
    if expected == KeyType::BigInt || !strings.contains(&base.as_str()) {
        return false;
    }
    let length = full
        .split_once('(')
        .and_then(|(_, rest)| rest.split(')').next())
        .and_then(|digits| digits.trim().parse::<u32>().ok());
    length.is_none_or(|length| {
        length
            == match expected {
                KeyType::Uuid => 36,
                _ => 26,
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_types_hold_their_keys() {
        assert!(holds(KeyType::BigInt, "integer"));
        assert!(holds(KeyType::BigInt, "bigint unsigned"));
        assert!(!holds(KeyType::Uuid, "bigint"));
        assert!(holds(KeyType::Uuid, "uuid"));
        assert!(!holds(KeyType::Ulid, "uuid"));
        assert!(holds(KeyType::Uuid, "varchar(36)"));
        assert!(holds(KeyType::Ulid, "char(26)"));
        assert!(!holds(KeyType::Ulid, "char(36)"));
        assert!(holds(KeyType::Ulid, "text"));
        assert!(holds(KeyType::Uuid, "character varying(36)"));
        assert!(!holds(KeyType::BigInt, "varchar(36)"));
        assert!(!holds(KeyType::Uuid, "datetime"));
    }
}
