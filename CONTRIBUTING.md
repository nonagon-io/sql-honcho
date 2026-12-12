# Contributing to sql-honcho

Thanks for wanting to help. Bug fixes, driver fixes, tests and small
improvements are welcome as pull requests. For anything bigger, read the
next two sections first so your work doesn't go to waste.

## Open an issue before a big change

If a change adds a feature, a new dependency, a new setting or touches
several parts of the app, open an issue describing it first and wait for a
reply. A design can usually be agreed in a few comments, and it's much
cheaper than reworking a finished pull request.

Typo fixes, small bug fixes and test additions don't need an issue.

## sql-honcho and sql-honcho Pro

sql-honcho is built by Nonagon Co., Ltd. This repository is the open core:
it's MIT licensed, it builds a complete SQL client on its own, and
everything in it stays free.

The official app, which will be sold at sql-honcho.nonagon.io, is built
from this core plus a closed source set of Pro features, unlocked with a
paid license. Your contributions here are part of that app too, under the
MIT license you contribute them under. Paying users fund the work on the
free core.

These areas are Pro, so pull requests that add them to the core won't be
merged:

- Schema compare and migration scripts
- Data compare between databases
- Pivot tables and export to Excel PivotTables
- The visual query builder
- ER diagrams
- Import wizards and large exports to Excel, JSON or INSERT statements
- Charts from results
- The AI assistant
- Enterprise drivers (Oracle, Snowflake, BigQuery, ClickHouse, Redshift)
- Test data generation
- Query requests: sending a query to a teammate to review and run on their connection
- Team features: sync, shared workspaces, audit logs, approvals, SSO

Some of these will also have a basic free version in the core. If you're
not sure whether an idea falls inside one of them, ask in an issue. The
list can change, but features that are free today won't move to Pro.

## Building and testing

See the Build and Tests sections of the README. Before you push:

    cargo fmt --all
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace

Driver changes should also pass the conformance suite against the
databases in Docker (`docker/up.sh`, then `HONCHO_IT=1 cargo test -p
honcho-db`). CI runs all of this on macOS, Windows and Linux.

Please add a test with each bug fix, ideally one that fails before the fix.

## Pull requests

- Keep one change per pull request.
- Write commit subjects in the imperative and keep them short ("fix
  tab order after closing a pane"). Add a body only when the why isn't
  obvious.
- Comments in code should explain why, not what.
- Match the style of the code around your change.

## Sign your commits (DCO)

Every commit must carry a `Signed-off-by` line certifying the
[Developer Certificate of Origin](https://developercertificate.org/): in
short, that you wrote the change or otherwise have the right to submit it
under the project's license.

Git adds the line for you with `-s`:

    git commit -s -m "fix tab order after closing a pane"

which ends the message with

    Signed-off-by: Your Name <you@example.com>

using the name and email from your git config. Use your real name or the
name you're known by; anonymous sign-offs can't be accepted.

Forgot it? Sign the last commit with `git commit --amend -s --no-edit`, or
every commit on your branch with `git rebase --signoff main`, then force
push your branch.

There is no contributor license agreement. You keep the copyright on your
work, and it's licensed to everyone, Nonagon included, under the MIT
license.

## Reporting security issues

Please don't open a public issue for a security problem. Email
support@nonagon.co.th instead, and we'll reply within a few days.

## Code of conduct

Be kind and assume good intent. Harassment or personal attacks get you
removed from the project.
