//! The package settings (`TEAMS_*`), the PHP twin's `config/teams.php`.
//!
//! Every value is kept as the text the environment gave and read through a typed accessor. A
//! value that is not set (absent or blank, a host's `KEY=`) means the documented default; a
//! present value of the wrong shape stops the boot ([`TeamsConfig::validate`]) instead of
//! quietly falling back, as PHP's `TeamsConfig` throws.

use approvals_for_rust_laravel::ApprovalRule;
use enums_for_rust_laravel::Helpers;
use laravel::config::Section;
use laravel::context::Context;
use laravel::time::Span;
use package_toolkit_for_rust_laravel::translation;

use crate::key::KeyType;

/// The package's settings, read from the environment with the PHP twin's env names.
///
/// Settings PHP keeps in the config file without an env variable read `TEAMS_<KEY>` here
/// (`TEAMS_ROLES_OWNER`, `TEAMS_ROLES_ADMIN`). Hosts may also set them in code with
/// `config.section_mut::<TeamsConfig>()`.
#[derive(Clone, Debug, Section)]
pub struct TeamsConfig {
    /// Run the package migrations (`TEAMS_RUN_MIGRATIONS`); off when the host copies them.
    #[env("TEAMS_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// The key type of the morph columns pointing at host models (`TEAMS_KEY_TYPE`): only
    /// `bigint` is supported.
    #[env("TEAMS_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// The teams table's key type (`TEAMS_PRIMARY_KEY_TYPE`: `bigint`, `uuid` or `ulid`). Set it
    /// before the migrations run.
    #[env("TEAMS_PRIMARY_KEY_TYPE", default = "bigint")]
    pub primary_key_type: String,

    /// Where roles live (`TEAMS_ROLES_PROVIDER`: `array` or `database`).
    #[env("TEAMS_ROLES_PROVIDER", default = "array")]
    pub roles_provider: String,

    /// The role a team's owner holds (`TEAMS_ROLES_OWNER`).
    #[env("TEAMS_ROLES_OWNER", default = "owner")]
    pub roles_owner: String,

    /// The role a previous owner is demoted to (`TEAMS_ROLES_ADMIN`).
    #[env("TEAMS_ROLES_ADMIN", default = "admin")]
    pub roles_admin: String,

    /// The role new members get when none is given (`TEAMS_DEFAULT_ROLE`).
    #[env("TEAMS_DEFAULT_ROLE", default = "member")]
    pub roles_default: String,

    /// Per-team role overrides (`TEAMS_PER_TEAM_ROLES`).
    #[env("TEAMS_PER_TEAM_ROLES", default = "false")]
    pub roles_per_team: String,

    /// Cache the database role provider (`TEAMS_ROLES_CACHE`).
    #[env("TEAMS_ROLES_CACHE", default = "false")]
    pub roles_cache: String,

    /// The role cache store (`TEAMS_ROLES_CACHE_STORE`); blank is the default store.
    #[env("TEAMS_ROLES_CACHE_STORE", default = "")]
    pub roles_cache_store: String,

    /// The role cache key (`TEAMS_ROLES_CACHE_KEY`).
    #[env("TEAMS_ROLES_CACHE_KEY", default = "teams.roles")]
    pub roles_cache_key: String,

    /// The role cache lifetime in seconds, 1–31536000 (`TEAMS_ROLES_CACHE_TTL`).
    #[env("TEAMS_ROLES_CACHE_TTL", default = "3600")]
    pub roles_cache_ttl: String,

    /// How long an invite lasts when none is given (`TEAMS_INVITES_EXPIRES_AFTER`, a positive
    /// interval such as `7 days` or `P7D`).
    #[env("TEAMS_INVITES_EXPIRES_AFTER", default = "7 days")]
    pub invites_expires_after: String,

    /// The generated invite code's length, 8–128 (`TEAMS_INVITES_CODE_LENGTH`).
    #[env("TEAMS_INVITES_CODE_LENGTH", default = "32")]
    pub invites_code_length: String,

    /// How long after its expiry a membership is pruned (`TEAMS_MEMBERS_PRUNE_AFTER`).
    #[env("TEAMS_MEMBERS_PRUNE_AFTER", default = "30 days")]
    pub members_prune_after: String,

    /// The expiring-membership window in days, 1–3660 (`TEAMS_MEMBERS_EXPIRING_WITHIN`).
    #[env("TEAMS_MEMBERS_EXPIRING_WITHIN", default = "7")]
    pub members_expiring_within: String,

    /// Memberships may start later (`TEAMS_MEMBERS_START_DATES`).
    #[env("TEAMS_MEMBERS_START_DATES", default = "false")]
    pub members_start_dates: String,

    /// How long after its last update a resolved join request is pruned
    /// (`TEAMS_JOIN_REQUESTS_PRUNE_AFTER`).
    #[env("TEAMS_JOIN_REQUESTS_PRUNE_AFTER", default = "30 days")]
    pub join_requests_prune_after: String,

    /// Route join requests through the approvals engine (`TEAMS_APPROVALS`).
    #[env("TEAMS_APPROVALS", default = "false")]
    pub approvals: String,

    /// The default approval rule (`TEAMS_APPROVALS_RULE`).
    #[env("TEAMS_APPROVALS_RULE", default = "unanimous")]
    pub approvals_rule: String,

    /// The default approval quorum, at least 1 (`TEAMS_APPROVALS_QUORUM`); blank is none.
    #[env("TEAMS_APPROVALS_QUORUM", default = "")]
    pub approvals_quorum: String,

    /// Answer the `teams.<permission>` abilities in [`gate`](crate::gate) (`TEAMS_REGISTER_GATE`).
    #[env("TEAMS_REGISTER_GATE", default = "true")]
    pub gate_register: String,

    /// The ability prefix (`TEAMS_GATE_PREFIX`).
    #[env("TEAMS_GATE_PREFIX", default = "teams")]
    pub gate_prefix: String,

    /// The ability that means "owns the team" (`TEAMS_GATE_OWNER_ABILITY`).
    #[env("TEAMS_GATE_OWNER_ABILITY", default = "owner")]
    pub gate_owner_ability: String,

    /// The queue connection for team notifications (`TEAMS_NOTIFY_CONNECTION`); blank is the
    /// default connection. The package sends no notification itself: the host's listeners
    /// that turn team events into notifications queue them on
    /// [`notification_connection`](Self::notification_connection), and `teams:doctor` names it.
    #[env("TEAMS_NOTIFY_CONNECTION", default = "")]
    pub notifications_queue_connection: String,

    /// The route parameter [`SetTeamContext`](crate::SetTeamContext) reads
    /// (`TEAMS_CONTEXT_ROUTE_PARAMETER`).
    #[env("TEAMS_CONTEXT_ROUTE_PARAMETER", default = "team")]
    pub context_route_parameter: String,

    /// What a non-member gets: 404 or 403 (`TEAMS_CONTEXT_DENY_STATUS`).
    #[env("TEAMS_CONTEXT_DENY_STATUS", default = "404")]
    pub context_deny_status: String,

    /// Check the acting member again in queued jobs (`TEAMS_CONTEXT_RECHECK_QUEUED_JOBS`).
    #[env("TEAMS_CONTEXT_RECHECK_QUEUED_JOBS", default = "false")]
    pub context_recheck_queued_jobs: String,

    /// What a scoped read does without a context: `empty` or `throw`
    /// (`TEAMS_SCOPING_WITHOUT_CONTEXT`).
    #[env("TEAMS_SCOPING_WITHOUT_CONTEXT", default = "empty")]
    pub scoping_without_context: String,

    /// Nested teams (`TEAMS_NESTING`).
    #[env("TEAMS_NESTING", default = "false")]
    pub nesting: String,

    /// How deep below its root a team may sit, 1–100 (`TEAMS_NESTING_MAX_DEPTH`).
    #[env("TEAMS_NESTING_MAX_DEPTH", default = "4")]
    pub nesting_max_depth: String,

    /// A role held on a team applies on every team below it (`TEAMS_INHERIT_ROLES_DOWN`).
    #[env("TEAMS_INHERIT_ROLES_DOWN", default = "false")]
    pub nesting_inherit_roles_down: String,

    /// The permissions-for-rust-laravel bridge (`TEAMS_PERMISSIONS_BRIDGE`); needs the
    /// `permissions` cargo feature.
    #[env("TEAMS_PERMISSIONS_BRIDGE", default = "false")]
    pub permissions_bridge: String,
}

/// A blank value means "not set".
fn set(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

fn flag(key: &str, value: &str) -> Result<bool, String> {
    match set(value).map(str::to_ascii_lowercase).as_deref() {
        None | Some("0" | "false" | "no" | "off") => Ok(false),
        Some("1" | "true" | "yes" | "on") => Ok(true),
        Some(other) => Err(format!(
            "Configuration value [{key}] must be a boolean (true/false, 1/0, yes/no, on/off), [{other}] given."
        )),
    }
}

fn integer(key: &str, value: &str, default: i64, min: i64, max: i64) -> Result<i64, String> {
    let Some(text) = set(value) else {
        return Ok(default);
    };
    match text.parse::<i64>() {
        Ok(number) if (min..=max).contains(&number) => Ok(number),
        _ => Err(format!(
            "Configuration value [{key}] must be an integer between {min} and {max}, [{text}] given."
        )),
    }
}

fn one_of<'a>(key: &str, value: &'a str, default: &'a str, allowed: &[&str]) -> Result<&'a str, String> {
    let Some(text) = set(value) else {
        return Ok(default);
    };
    if allowed.contains(&text) {
        Ok(text)
    } else {
        Err(format!(
            "Configuration value [{key}] must be one of [{}], [{text}] given.",
            allowed.join(", ")
        ))
    }
}

fn text(value: &str, default: &str) -> String {
    set(value).unwrap_or(default).to_owned()
}

/// A relative interval: jiff's friendly form (`7 days`, `1 week 2 days`) or ISO 8601 (`P7D`).
/// Anything that does not parse, is negative, or is zero when `allow_zero` is off, fails with
/// the PHP twin's message.
fn interval(key: &str, value: &str, default: &str, allow_zero: bool) -> Result<Span, String> {
    let given = set(value).unwrap_or(default);
    let parsed = given.parse::<Span>().ok().filter(|span| {
        let sign = span.signum();
        if allow_zero { sign >= 0 } else { sign > 0 }
    });
    parsed.ok_or_else(|| {
        let expectation = if allow_zero {
            "non_negative_interval"
        } else {
            "positive_interval"
        };
        translation::trans_with(
            "teams::errors.invalid_config_value",
            &[
                ("key", key),
                (
                    "expected",
                    &translation::trans(&format!("teams::errors.config_expectations.{expectation}")),
                ),
                ("given", given),
            ],
        )
    })
}

impl TeamsConfig {
    /// The current settings; the defaults outside an application (never a panic).
    #[must_use]
    pub fn current() -> Self {
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// Checks every value, as PHP's strict readers do on first use.
    ///
    /// # Errors
    ///
    /// The first value of the wrong shape, as a message naming its PHP config key.
    pub fn validate(&self) -> Result<(), String> {
        let key_type = one_of("teams.key_type", &self.key_type, "bigint", &["bigint", "uuid", "ulid"])?;
        if key_type != crate::key::host_key_type() {
            return Err(format!(
                "[TEAMS_KEY_TYPE] must be \"{}\", the host key type this build stores (enable the `uuid-keys` or `ulid-keys` feature for another), [{}] given.",
                crate::key::host_key_type(),
                self.key_type.trim()
            ));
        }
        one_of(
            "teams.primary_key_type",
            &self.primary_key_type,
            "bigint",
            &["bigint", "uuid", "ulid"],
        )?;
        let siblings = crate::key::sibling_team_key_type();
        if siblings != "bigint" && self.primary_key_type().as_str() != siblings {
            return Err(format!(
                "[TEAMS_PRIMARY_KEY_TYPE] must be \"{siblings}\", the team key type this build gives options, contacts and permissions (the `{siblings}-ids` feature), [{}] given.",
                self.primary_key_type.trim()
            ));
        }
        one_of(
            "teams.roles.provider",
            &self.roles_provider,
            "array",
            &["array", "database"],
        )?;
        flag("teams.roles.per_team", &self.roles_per_team)?;
        flag("teams.roles.cache.enabled", &self.roles_cache)?;
        integer("teams.roles.cache.ttl", &self.roles_cache_ttl, 3600, 1, 31_536_000)?;
        interval(
            "teams.invites.expires_after",
            &self.invites_expires_after,
            "7 days",
            false,
        )?;
        integer("teams.invites.code_length", &self.invites_code_length, 32, 8, 128)?;
        interval("teams.members.prune_after", &self.members_prune_after, "30 days", true)?;
        integer(
            "teams.members.expiring_within",
            &self.members_expiring_within,
            7,
            1,
            3660,
        )?;
        flag("teams.members.start_dates", &self.members_start_dates)?;
        interval(
            "teams.join_requests.prune_after",
            &self.join_requests_prune_after,
            "30 days",
            true,
        )?;
        flag("teams.approvals.enabled", &self.approvals)?;
        self.try_approval_rule()?;
        if set(&self.approvals_quorum).is_some() {
            integer("teams.approvals.quorum", &self.approvals_quorum, 1, 1, i64::MAX)?;
        }
        flag("teams.gate.register", &self.gate_register)?;
        integer("teams.context.deny_status", &self.context_deny_status, 404, 403, 404)?;
        flag("teams.context.recheck_queued_jobs", &self.context_recheck_queued_jobs)?;
        one_of(
            "teams.scoping.without_context",
            &self.scoping_without_context,
            "empty",
            &["empty", "throw"],
        )?;
        flag("teams.nesting.enabled", &self.nesting)?;
        integer("teams.nesting.max_depth", &self.nesting_max_depth, 4, 1, 100)?;
        flag("teams.nesting.inherit_roles_down", &self.nesting_inherit_roles_down)?;
        flag("teams.permissions.bridge", &self.permissions_bridge)?;
        Ok(())
    }

    /// The teams table's key type.
    #[must_use]
    pub fn primary_key_type(&self) -> KeyType {
        KeyType::parse(set(&self.primary_key_type).unwrap_or("bigint")).unwrap_or(KeyType::BigInt)
    }

    /// Whether roles are stored in the database.
    #[must_use]
    pub fn uses_database_roles(&self) -> bool {
        set(&self.roles_provider) == Some("database")
    }

    /// The owner role.
    #[must_use]
    pub fn owner_role(&self) -> String {
        text(&self.roles_owner, "owner")
    }

    /// The admin role.
    #[must_use]
    pub fn admin_role(&self) -> String {
        text(&self.roles_admin, "admin")
    }

    /// The default member role.
    #[must_use]
    pub fn default_role(&self) -> String {
        text(&self.roles_default, "member")
    }

    /// Whether per-team role overrides are on.
    #[must_use]
    pub fn per_team_roles(&self) -> bool {
        flag("", &self.roles_per_team).unwrap_or(false)
    }

    /// Whether the database role provider is cached.
    #[must_use]
    pub fn roles_cached(&self) -> bool {
        flag("", &self.roles_cache).unwrap_or(false)
    }

    /// The role cache store, `None` for the default store.
    #[must_use]
    pub fn cache_store(&self) -> Option<String> {
        set(&self.roles_cache_store).map(str::to_owned)
    }

    /// The role cache key.
    #[must_use]
    pub fn cache_key(&self) -> String {
        text(&self.roles_cache_key, "teams.roles")
    }

    /// The role cache lifetime in seconds.
    #[must_use]
    pub fn cache_ttl(&self) -> i64 {
        integer("", &self.roles_cache_ttl, 3600, 1, 31_536_000).unwrap_or(3600)
    }

    /// The default invite lifetime.
    #[must_use]
    pub fn invite_expires_after(&self) -> Span {
        interval("", &self.invites_expires_after, "7 days", false).unwrap_or_else(|_| Span::new().days(7))
    }

    /// The generated invite code's length.
    #[must_use]
    pub fn invite_code_length(&self) -> usize {
        usize::try_from(integer("", &self.invites_code_length, 32, 8, 128).unwrap_or(32)).unwrap_or(32)
    }

    /// How long after its expiry a membership is pruned.
    #[must_use]
    pub fn members_prune_after(&self) -> Span {
        interval("", &self.members_prune_after, "30 days", true).unwrap_or_else(|_| Span::new().days(30))
    }

    /// The expiring-membership window in days.
    #[must_use]
    pub fn members_expiring_within(&self) -> i64 {
        integer("", &self.members_expiring_within, 7, 1, 3660).unwrap_or(7)
    }

    /// Whether memberships may start later.
    #[must_use]
    pub fn member_start_dates(&self) -> bool {
        flag("", &self.members_start_dates).unwrap_or(false)
    }

    /// How long after its last update a resolved join request is pruned.
    #[must_use]
    pub fn join_requests_prune_after(&self) -> Span {
        interval("", &self.join_requests_prune_after, "30 days", true).unwrap_or_else(|_| Span::new().days(30))
    }

    /// Whether join requests route through the approvals engine.
    #[must_use]
    pub fn approvals_enabled(&self) -> bool {
        flag("", &self.approvals).unwrap_or(false)
    }

    fn try_approval_rule(&self) -> Result<ApprovalRule, String> {
        let Some(value) = set(&self.approvals_rule) else {
            return Ok(ApprovalRule::Unanimous);
        };
        ApprovalRule::try_from_value(value).ok_or_else(|| {
            format!(
                "Configuration value [teams.approvals.rule] must be one of [unanimous, quorum, any, weighted], [{value}] given."
            )
        })
    }

    /// The default approval rule.
    #[must_use]
    pub fn approval_rule(&self) -> ApprovalRule {
        self.try_approval_rule().unwrap_or(ApprovalRule::Unanimous)
    }

    /// The default approval quorum.
    #[must_use]
    pub fn approval_quorum(&self) -> Option<i64> {
        set(&self.approvals_quorum).and_then(|_| integer("", &self.approvals_quorum, 1, 1, i64::MAX).ok())
    }

    /// Whether the gate helpers answer.
    #[must_use]
    pub fn gate_registered(&self) -> bool {
        flag("", &self.gate_register).unwrap_or(true)
    }

    /// The ability prefix.
    #[must_use]
    pub fn gate_prefix(&self) -> String {
        text(&self.gate_prefix, "teams")
    }

    /// The owner ability's short name.
    #[must_use]
    pub fn gate_owner_ability(&self) -> String {
        text(&self.gate_owner_ability, "owner")
    }

    /// The notification queue connection, `None` for the default one: queue the host's team
    /// notifications on it (`.on_connection(..)`).
    #[must_use]
    pub fn notification_connection(&self) -> Option<String> {
        set(&self.notifications_queue_connection).map(str::to_owned)
    }

    /// The route parameter the context middleware reads.
    #[must_use]
    pub fn context_route_parameter(&self) -> String {
        text(&self.context_route_parameter, "team")
    }

    /// The status a non-member gets.
    #[must_use]
    pub fn context_deny_status(&self) -> u16 {
        u16::try_from(integer("", &self.context_deny_status, 404, 403, 404).unwrap_or(404)).unwrap_or(404)
    }

    /// Whether queued jobs check their acting member again.
    #[must_use]
    pub fn recheck_queued_jobs(&self) -> bool {
        flag("", &self.context_recheck_queued_jobs).unwrap_or(false)
    }

    /// Whether a scoped read without a context fails rather than returning no rows.
    #[must_use]
    pub fn throw_without_context(&self) -> bool {
        set(&self.scoping_without_context) == Some("throw")
    }

    /// Whether nested teams are on.
    #[must_use]
    pub fn nesting_enabled(&self) -> bool {
        flag("", &self.nesting).unwrap_or(false)
    }

    /// How deep below its root a team may sit.
    #[must_use]
    pub fn nesting_max_depth(&self) -> i64 {
        integer("", &self.nesting_max_depth, 4, 1, 100).unwrap_or(4)
    }

    /// Whether roles inherit down (only with nesting on).
    #[must_use]
    pub fn inherit_roles_down(&self) -> bool {
        self.nesting_enabled() && flag("", &self.nesting_inherit_roles_down).unwrap_or(false)
    }

    /// Whether the permissions bridge is switched on.
    #[must_use]
    pub fn permissions_bridge(&self) -> bool {
        flag("", &self.permissions_bridge).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals_follow_the_php_rules() {
        assert!(interval("k", "7 days", "7 days", false).is_ok());
        assert!(interval("k", "P7D", "7 days", false).is_ok());
        assert!(interval("k", "", "7 days", false).is_ok());
        assert!(interval("k", "0 days", "7 days", false).is_err());
        assert!(interval("k", "0 days", "7 days", true).is_ok());
        assert!(interval("k", "-1 day", "7 days", true).is_err());
        assert!(interval("k", "soon", "7 days", true).is_err());
    }

    #[test]
    fn integers_and_flags_are_strict() {
        assert_eq!(integer("k", " ", 32, 8, 128), Ok(32));
        assert!(integer("k", "abc", 32, 8, 128).is_err());
        assert!(integer("k", "7", 32, 8, 128).is_err());
        assert_eq!(flag("k", "On"), Ok(true));
        assert!(flag("k", "maybe").is_err());
        let mut config = TeamsConfig {
            key_type: crate::key::host_key_type().to_owned(),
            primary_key_type: crate::key::sibling_team_key_type().to_owned(),
            ..TeamsConfig::default()
        };
        assert!(config.validate().is_ok());
        config.context_deny_status = "500".to_owned();
        assert!(config.validate().is_err());
        config.context_deny_status = "403".to_owned();
        config.key_type = if crate::key::host_key_type() == "uuid" {
            "ulid"
        } else {
            "uuid"
        }
        .to_owned();
        assert!(config.validate().is_err(), "a key type this build doesn't store");
        config.key_type = crate::key::host_key_type().to_owned();
        assert!(config.validate().is_ok());
        config.key_type = "string".to_owned();
        assert!(config.validate().is_err());
        config.key_type = crate::key::host_key_type().to_owned();
        if crate::key::sibling_team_key_type() != "bigint" {
            config.primary_key_type = "bigint".to_owned();
            assert!(config.validate().is_err(), "a team key type the siblings don't store");
        }
    }
}
