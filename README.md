<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/teams-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=teams-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/teams-for-rust-laravel/main/art/hero.png" alt="Teams for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/teams-for-rust-laravel"><img src="https://img.shields.io/crates/v/teams-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/teams-for-rust-laravel"><img src="https://img.shields.io/docsrs/teams-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/teams-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/teams-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/teams-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/teams-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=teams-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Teams for Rust Laravel

Teams for Laravel Rust: members with roles and permissions, single-use invites, join requests
with optional approval rounds, nested teams, uuid or ulid team keys and per-team data isolation
that fails closed. The Rust twin of
[teams-for-laravel](https://github.com/roundly-consulting/teams-for-laravel), on the same tables.

## Installation

Requires Rust 1.99 and Laravel Rust 0.4. Teams builds on
[options](https://github.com/roundly-consulting/options-for-rust-laravel),
[approvals](https://github.com/roundly-consulting/approvals-for-rust-laravel),
[contacts](https://github.com/roundly-consulting/contacts-for-rust-laravel),
[addresses](https://github.com/roundly-consulting/addresses-for-rust-laravel) and
[connections](https://github.com/roundly-consulting/connections-for-rust-laravel), whose providers
you register.

```bash
cargo add teams-for-rust-laravel
cargo add options-for-rust-laravel
cargo add approvals-for-rust-laravel
cargo add contacts-for-rust-laravel
cargo add addresses-for-rust-laravel
cargo add connections-for-rust-laravel
```

For team-scoped grants, add `permissions-for-rust-laravel` and switch on the `permissions` feature:

```toml
[dependencies]
teams-for-rust-laravel = { version = "0.2", features = ["permissions"] }
permissions-for-rust-laravel = "0.2"
```

Members keyed by UUID or ULID take the `uuid-keys` / `ulid-keys` feature (`TEAMS_KEY_TYPE`). Teams
handed to options, contacts and permissions as UUIDs or ULIDs take `uuid-ids` / `ulid-ids`
(`TEAMS_PRIMARY_KEY_TYPE`):

```toml
teams-for-rust-laravel = { version = "0.2", features = ["permissions", "uuid-keys", "uuid-ids"] }
```

Your app's own `laravel-rust` driver feature (`database-postgres`, `database-mysql` or
`database-sqlite`) completes the build; the crate's driver features are for its standalone builds,
tests and docs.rs only.

```rust
Application::configure().with_providers(|providers| {
    providers.add(OptionsServiceProvider::new());
    providers.add(ApprovalsServiceProvider::new().approver::<User>().approvable::<JoinRequest>());
    providers.add(ContactsServiceProvider);
    providers.add(AddressesServiceProvider);
    providers.add(ConnectionsServiceProvider);
    providers.add(TeamsServiceProvider::new().member::<User>().scoped::<Project>());
});
```

## Usage

```rust
use teams_for_rust_laravel::data::CreateTeam;
use teams_for_rust_laravel::{for_team, invites, run_as, scoped, teams};

let acme = teams().await?.create_team(CreateTeam::new("Acme").owner(owner.clone())).await?;

// A single-use invite: the first accept seats the member, a second one is refused.
let invite = for_team(&acme).invites().create("member").await?;
invites().accept_code(&invite.code, &ada, None).await?;
assert!(invites().accept_code(&invite.code, &grace, None).await.is_err());

// Team-scoped rows: stamped on create, and read through `scoped`, which fails closed.
run_as(&acme, async { create!(Project { name: "Rocket", .. }).await }).await??;
let inside = run_as(&acme, async { scoped::<Project>().await?.count().await }).await??;
let outside = scoped::<Project>().await?.count().await?;
assert_eq!((inside, outside), (1, 0));

// Switching is checked against the membership.
teams().await?.switch_to(&acme, Some(&ada)).await?;
assert!(teams().await?.switch_to(&acme, Some(&grace)).await.is_err());
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/teams-for-rust-laravel](https://roundly-consulting.com/open-source/docs/teams-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=teams-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=teams-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=teams-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
