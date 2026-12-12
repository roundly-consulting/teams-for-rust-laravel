//! Strict config and the boot checks: a mistyped setting stops the boot instead of falling back.

// Integer host keys and a free team key type: the `uuid-keys` / `ulid-keys` / `uuid-ids` /
// `ulid-ids` builds run tests/string_keys.rs.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use teams_for_rust_laravel::{TeamsConfig, teams};

#[laravel::test]
async fn the_test_application_boots() {
    common::configure()
        .create()
        .boot()
        .await
        .unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn the_defaults_are_valid_and_match_php() {
    let config = TeamsConfig::default();
    assert_eq!(config.validate(), Ok(()));
    assert_eq!(config.default_role(), "member");
    assert_eq!(config.owner_role(), "owner");
    assert_eq!(config.admin_role(), "admin");
    assert_eq!(config.invite_code_length(), 32);
    assert!(!config.per_team_roles());
    assert!(!config.recheck_queued_jobs());
    assert!(!config.approvals_enabled());
    assert!(!config.permissions_bridge());
    assert_eq!(config.context_deny_status(), 404);
    assert_eq!(config.context_route_parameter(), "team");
}

/// Writes one raw setting.
type Set = fn(&mut TeamsConfig, &str);

// One table of PHP's strict-config cases; splitting it hides the coverage.
#[allow(clippy::too_many_lines)]
#[test]
fn every_mistyped_setting_is_refused() {
    let cases: [(&str, Set, &str); 22] = [
        (
            "TEAMS_PER_TEAM_ROLES",
            |config, value| config.roles_per_team = value.into(),
            "sometimes",
        ),
        (
            "TEAMS_ROLES_CACHE",
            |config, value| config.roles_cache = value.into(),
            "maybe",
        ),
        (
            "TEAMS_APPROVALS",
            |config, value| config.approvals = value.into(),
            "yes please",
        ),
        (
            "TEAMS_REGISTER_GATE",
            |config, value| config.gate_register = value.into(),
            "2",
        ),
        (
            "TEAMS_APPROVALS_RULE",
            |config, value| config.approvals_rule = value.into(),
            "majority",
        ),
        (
            "TEAMS_APPROVALS_QUORUM",
            |config, value| config.approvals_quorum = value.into(),
            "0",
        ),
        (
            "TEAMS_ROLES_PROVIDER",
            |config, value| config.roles_provider = value.into(),
            "ldap",
        ),
        (
            "TEAMS_INVITES_CODE_LENGTH",
            |config, value| config.invites_code_length = value.into(),
            "7",
        ),
        (
            "TEAMS_INVITES_CODE_LENGTH",
            |config, value| config.invites_code_length = value.into(),
            "129",
        ),
        (
            "TEAMS_INVITES_EXPIRES_AFTER",
            |config, value| config.invites_expires_after = value.into(),
            "0 days",
        ),
        (
            "TEAMS_MEMBERS_PRUNE_AFTER",
            |config, value| config.members_prune_after = value.into(),
            "-1 day",
        ),
        (
            "TEAMS_JOIN_REQUESTS_PRUNE_AFTER",
            |config, value| config.join_requests_prune_after = value.into(),
            "soon",
        ),
        (
            "TEAMS_MEMBERS_EXPIRING_WITHIN",
            |config, value| config.members_expiring_within = value.into(),
            "0",
        ),
        (
            "TEAMS_ROLES_CACHE_TTL",
            |config, value| config.roles_cache_ttl = value.into(),
            "an hour",
        ),
        (
            "TEAMS_ROLES_CACHE_TTL",
            |config, value| config.roles_cache_ttl = value.into(),
            "0",
        ),
        (
            "TEAMS_CONTEXT_DENY_STATUS",
            |config, value| config.context_deny_status = value.into(),
            "200",
        ),
        (
            "TEAMS_CONTEXT_RECHECK_QUEUED_JOBS",
            |config, value| config.context_recheck_queued_jobs = value.into(),
            "x",
        ),
        (
            "TEAMS_SCOPING_WITHOUT_CONTEXT",
            |config, value| config.scoping_without_context = value.into(),
            "all",
        ),
        ("TEAMS_NESTING", |config, value| config.nesting = value.into(), "deep"),
        (
            "TEAMS_NESTING_MAX_DEPTH",
            |config, value| config.nesting_max_depth = value.into(),
            "0",
        ),
        (
            "TEAMS_PRIMARY_KEY_TYPE",
            |config, value| config.primary_key_type = value.into(),
            "guid",
        ),
        (
            "TEAMS_PERMISSIONS_BRIDGE",
            |config, value| config.permissions_bridge = value.into(),
            "on-ish",
        ),
    ];
    for (name, set, value) in cases {
        let mut config = TeamsConfig::default();
        set(&mut config, value);
        assert!(config.validate().is_err(), "{name}={value} passed");
    }
    // The boundaries PHP accepts.
    for (set, value) in [
        (
            (|config, value| config.invites_code_length = value) as fn(&mut TeamsConfig, String),
            "8",
        ),
        (|config, value| config.invites_code_length = value, "128"),
        (|config, value| config.members_prune_after = value, "0 days"),
        (|config, value| config.approvals_quorum = value, ""),
        (|config, value| config.roles_per_team = value, "on"),
        (|config, value| config.roles_per_team = value, "0"),
    ] {
        let mut config = TeamsConfig::default();
        set(&mut config, value.to_owned());
        assert_eq!(config.validate(), Ok(()), "{value}");
    }
}

#[laravel::test]
async fn an_invalid_setting_stops_the_boot() {
    for (key, value) in [
        ("TEAMS_INVITES_EXPIRES_AFTER", "-1 day"),
        ("TEAMS_ROLES_PROVIDER", "ldap"),
    ] {
        let error = common::create_with(&[(key, value)])
            .boot()
            .await
            .err()
            .map_or_default(|error| error.to_string());
        assert!(!error.is_empty(), "{key}={value} booted");
    }
}

#[cfg(feature = "permissions")]
#[laravel::test]
async fn the_bridge_needs_scoped_assignments() {
    let error = common::create_with(&[("TEAMS_PERMISSIONS_BRIDGE", "true")])
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    assert!(
        error.contains("PERMISSIONS_ASSIGNMENTS") || error.contains("assignments"),
        "{error}"
    );
}

#[cfg(not(feature = "permissions"))]
#[laravel::test]
async fn the_bridge_needs_the_permissions_feature() {
    let error = common::create_with(&[("TEAMS_PERMISSIONS_BRIDGE", "true")])
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    // A Rust app turns on a Cargo feature; it installs no PHP package.
    assert!(error.contains("`permissions` Cargo feature"), "{error}");
    assert!(!error.contains("permissions-for-laravel"), "{error}");
}

#[test]
fn the_api_needs_an_application() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    let Ok(runtime) = runtime else { return };
    let outcome = runtime.block_on(async { teams().await.map(|_| ()) });
    assert!(outcome.is_err(), "outside an app: {outcome:?}");
    // Reading config outside an app falls back to the defaults instead of panicking.
    assert_eq!(TeamsConfig::current().default_role(), "member");
}
