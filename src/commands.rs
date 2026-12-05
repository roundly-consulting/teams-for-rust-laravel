//! The `teams:*` console commands, with the PHP twin's names, arguments, options and output.

use laravel::console::{Console, command};
use laravel::time::Timestamp;

use crate::config::TeamsConfig;
use crate::data::{ScopedModelReport, TeamKeyReport};
use crate::helper::{api, for_team, invites, join_requests, members};
use crate::models::{Member, now};

/// Lists the registered team roles and their permissions.
#[command("teams:roles")]
pub async fn roles(console: &mut Console) -> laravel::Result<u8> {
    let roles = api().await?.roles().await?.all().await?;
    if roles.is_empty() {
        console.info("No roles are registered.");
        return Ok(0);
    }
    let rows: Vec<[String; 3]> = roles
        .into_iter()
        .map(|role| [role.key, role.name, role.permissions.join(", ")])
        .collect();
    console.table(["Key", "Name", "Permissions"], rows);
    Ok(0)
}

/// Lists the registered permissions and their groups.
#[command("teams:permissions")]
pub async fn permissions(console: &mut Console) -> laravel::Result<u8> {
    let permissions = api().await?.permissions().await?.all();
    if permissions.is_empty() {
        console.info("No permissions are registered.");
        return Ok(0);
    }
    let rows: Vec<[String; 3]> = permissions
        .into_iter()
        .map(|permission| [permission.key, permission.name, permission.group])
        .collect();
    console.table(["Key", "Name", "Group"], rows);
    Ok(0)
}

/// Deletes invites that expired more than a month ago.
#[command("teams:invites:prune")]
pub async fn prune_invites(console: &mut Console) -> laravel::Result<u8> {
    let pruned = invites().prune().await?;
    console.info(format!("Pruned {pruned} expired invite(s)."));
    Ok(0)
}

/// Resends an invite, rotating its code and extending its expiry.
#[command("teams:invites:resend")]
pub async fn resend_invite(
    /// The invite's code.
    code: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let invite = invites().find(&code).await?;
    let team = match &invite {
        Some(invite) => invite.load_team().await?,
        None => None,
    };
    let (Some(invite), Some(team)) = (invite, team) else {
        console.error(format!("No invite found for code \"{code}\"."));
        return Ok(1);
    };
    let invite = for_team(&team).invites().resend(&invite).await?;
    console.info(format!("Invite resent. New code: {}", invite.code));
    Ok(0)
}

/// Deletes members whose membership expired beyond the configured retention window.
#[command("teams:members:prune")]
pub async fn prune_members(console: &mut Console) -> laravel::Result<u8> {
    let pruned = members().prune().await?;
    console.info(format!("Pruned {pruned} expired member(s)."));
    Ok(0)
}

/// Reports memberships expiring within the configured window.
#[command("teams:members:expiring")]
pub async fn members_expiring(
    /// Window in days (defaults to `teams.members.expiring_within`).
    #[arg(long)]
    days: Option<i64>,
    /// Fire `MembershipExpiringSoon` for each listed membership.
    #[arg(long)]
    notify: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let days = days.unwrap_or_else(|| TeamsConfig::current().members_expiring_within());
    let listed = if notify {
        members().notify_expiring(Some(days)).await?
    } else {
        members().expiring(Some(days)).await?
    };
    if listed.is_empty() {
        console.info(format!("No memberships are expiring within {days} day(s)."));
        return Ok(0);
    }
    let reference = now();
    let rows: Vec<[String; 5]> = listed.iter().map(|member| expiring_row(member, reference)).collect();
    console.table(["Team", "Member", "Role", "Expires at", "In"], rows);
    if notify {
        console.info(format!(
            "Dispatched MembershipExpiringSoon for {} membership(s).",
            listed.len()
        ));
    }
    Ok(0)
}

fn expiring_row(member: &Member, reference: Timestamp) -> [String; 5] {
    [
        member.team_id.to_string(),
        format!("{} #{}", member.member_type, member.member_id),
        member.role.clone().unwrap_or_else(|| "—".to_owned()),
        member
            .expires_at
            .map_or_else(String::new, |at| at.strftime("%Y-%m-%d %H:%M:%S").to_string()),
        member
            .expires_at
            .map_or_else(String::new, |at| for_humans(at, reference)),
    ]
}

/// Carbon's `diffForHumans()` against now: `2 days from now`, `1 hour ago`.
pub(crate) fn for_humans(at: Timestamp, reference: Timestamp) -> String {
    let seconds = at.as_second() - reference.as_second();
    let (future, seconds) = (seconds >= 0, seconds.unsigned_abs());
    let (count, unit) = [
        (31_536_000, "year"),
        (2_628_000, "month"),
        (604_800, "week"),
        (86_400, "day"),
        (3_600, "hour"),
        (60, "minute"),
        (1, "second"),
    ]
    .into_iter()
    .find(|(size, _)| seconds >= *size)
    .map_or((0, "second"), |(size, unit)| (seconds / size, unit));
    let count = count.max(1);
    let plural = if count == 1 { "" } else { "s" };
    let direction = if future { "from now" } else { "ago" };
    format!("{count} {unit}{plural} {direction}")
}

/// Auto-declines pending join requests whose expiry has passed.
#[command("teams:join-requests:prune")]
pub async fn prune_join_requests(console: &mut Console) -> laravel::Result<u8> {
    let declined = join_requests().expire().await?;
    console.info(format!("Auto-declined {declined} expired join request(s)."));
    Ok(0)
}

/// Deletes join requests resolved longer ago than `TEAMS_JOIN_REQUESTS_PRUNE_AFTER` (the PHP
/// `JoinRequest::prunable()`, which `model:prune` runs; Laravel Rust has no `model:prune`).
#[command("teams:join-requests:purge")]
pub async fn purge_join_requests(console: &mut Console) -> laravel::Result<u8> {
    let deleted = join_requests().prune().await?;
    console.info(format!("Pruned {deleted} resolved join request(s)."));
    Ok(0)
}

/// Generates a team-scoped policy (`src/policies/<name>.rs`).
#[command("teams:policy")]
pub async fn policy(
    /// The policy's name (`ProjectPolicy`).
    name: String,
    /// Overwrite the policy if it already exists.
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some((class, file)) = policy_names(&name) else {
        console.error(format!("[{name}] is not a valid policy name."));
        return Ok(1);
    };
    let base = laravel::config().app.base_path.clone();
    let relative = format!("src/policies/{file}.rs");
    let path = base.join(&relative);
    if tokio::fs::try_exists(&path).await.unwrap_or(false) && !force {
        console.error(format!("Policy {class} already exists. Use --force to overwrite."));
        return Ok(1);
    }
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&path, policy_stub(&class)).await?;
    console.info(format!("Policy [{}] created successfully.", path.display()));
    Ok(0)
}

/// `project policy` → (`ProjectPolicy`, `project_policy`); `None` for anything that isn't a
/// plain identifier.
pub(crate) fn policy_names(name: &str) -> Option<(String, String)> {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .flat_map(split_camel)
        .collect();
    let first = words.first()?;
    if first.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let class = words
        .iter()
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |head| {
                head.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
            })
        })
        .collect();
    let file = words
        .iter()
        .map(|word| word.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("_");
    Some((class, file))
}

fn split_camel(word: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for c in word.chars() {
        if c.is_ascii_uppercase() && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        current.push(c);
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

pub(crate) fn policy_stub(class: &str) -> String {
    include_str!("../resources/stubs/team_policy.rs.stub").replace("{{ class }}", class)
}

/// Checks the team key type and every team-scoped model's team column and index.
#[command("teams:doctor")]
pub async fn doctor(console: &mut Console) -> laravel::Result<u8> {
    let teams = api().await?;
    let keys = report_keys(console, &teams.team_keys().await?);
    let scopes = report_scopes(console, &teams.scoped_models().await?);
    // PHP's `about` row: the host's own notification listeners queue on this connection.
    match TeamsConfig::current().notification_connection() {
        Some(connection) => console.info(format!("Team notifications queue on [{connection}].")),
        None => console.info("Team notifications queue on the default connection."),
    }
    Ok(u8::from(!(keys && scopes)))
}

fn report_keys(console: &mut Console, report: &TeamKeyReport) -> bool {
    let mut rows = vec![
        [
            "teams.primary_key_type".to_owned(),
            report.setting.to_string(),
            "OK".to_owned(),
        ],
        [
            report.model.clone(),
            report.model_key_type.to_string(),
            if report.setting == report.model_key_type {
                "OK".to_owned()
            } else {
                "differs from teams.primary_key_type".to_owned()
            },
        ],
    ];
    for column in &report.columns {
        let status = if !column.is_migrated() {
            "not migrated".to_owned()
        } else if column.matches {
            "OK".to_owned()
        } else {
            format!("cannot hold a {} key", report.model_key_type)
        };
        rows.push([
            column.name(),
            column.r#type.clone().unwrap_or_else(|| "-".to_owned()),
            status,
        ]);
    }
    console.table(["Team key", "Type", "Status"], rows);
    if !report.is_healthy() {
        for problem in report.problems() {
            console.error(problem);
        }
        return false;
    }
    console.info(format!("The team key is {} everywhere.", report.model_key_type));
    true
}

fn report_scopes(console: &mut Console, reports: &[ScopedModelReport]) -> bool {
    if reports.is_empty() {
        console.info("No team-scoped models were found.");
        return true;
    }
    let rows: Vec<[String; 4]> = reports
        .iter()
        .map(|report| {
            [
                report.model.clone(),
                report.table.clone(),
                report.column.clone(),
                if report.is_healthy() {
                    "OK".to_owned()
                } else {
                    report.problems().join("; ")
                },
            ]
        })
        .collect();
    console.table(["Model", "Table", "Column", "Status"], rows);
    let failing = reports.iter().filter(|report| !report.is_healthy()).count();
    if failing > 0 {
        console.error(format!("{failing} team-scoped model(s) are not safe to query."));
        return false;
    }
    console.info("Every team-scoped model has its team column and index.");
    true
}
