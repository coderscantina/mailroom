# Development workflow

Use this document when assigning work, changing shared interfaces or closing a milestone. Product requirements live in [the technical briefing](technical-briefing.md). Acceptance criteria live in [the milestone files](milestones/README.md).

## Begin an assignment

Read the assigned milestone, its dependencies, the decisions it links and the source files involved. State the files the task owns, the interface it consumes, the behavior it adds and the check that will exercise it. Inspect the existing code before editing.

Each task produces one usable behavior, such as a message sent with SMTP user `shop` showing up in the `shop` inbox, or `mailroom wait --extract code` printing a code. Keep tasks small enough to review in one pass. A milestone may hold several tasks, and its gate requires their integrated behavior.

Briefs are written for an agent that knows nothing about earlier conversations. A brief names its outcome, dependencies, owned files, current code (dated), numbered work, acceptance criteria, checks and handoff.

## Roles and module ownership

Four roles own the work. They are responsibilities, not people.

- **Integration**: API types and export, HTTP and startup, CLI, MCP, release tooling, gate evidence.
- **Mail**: SMTP sessions, parsing, extraction, tags, checks, release and chaos.
- **Storage**: schema and migrations, the writer, search, retention, the disk guard, the workload generator.
- **Frontend**: the web app, Kit components and tokens, locale catalogs.

| Module | Owned paths | Owner | Interface and test surface |
| --- | --- | --- | --- |
| API types | `crates/api`, `apps/web/src/generated` (generated) | Integration | Wire types, error codes, OpenAPI, TS export with drift check |
| HTTP and startup | `apps/server/src/{http,config.rs,state.rs,main.rs}` | Integration | Router, auth token, Host and Origin checks, limits, embedded assets, lifecycle |
| Live and wait | `apps/server/src/{events,wait}.rs` | Integration | SSE topics and cursors, wait and assert over the hub |
| MCP and CLI | `apps/server/src/{mcp,cli}` | Integration | MCP tools, stdio bridge, `sendmail`, `wait`, `list`, `ingest`, `export` |
| SMTP | `crates/smtp` | Mail | Session state machine, AUTH, TLS, chaos, limits, tested against real SMTP clients |
| Mail processing | `crates/mail` | Mail | Parse, summary, extraction, tag rules, HTML check, link check, release |
| Storage | `crates/store`, migrations | Storage | Writer, read pool, FTS queries, retention, disk guard |
| Workload | `crates/workload`, `scripts/demo-seed.*` | Storage | Generated mail for capacity tests and the demo |
| Vue data | `apps/web/src/{api,composables,services}` | Frontend | Typed client, Vue Query keys, live adapters |
| Vue experience | `apps/web/src/{views,components,assets,i18n}` | Frontend | Kit-based screens, shortcuts, tokens, translations |

Keep deep modules with small interfaces. The SMTP crate hands a complete message and its envelope to one ingest function and knows nothing of SQLite. Views know nothing of SQL. The search language is parsed in one place, and the store, rules and wait all use it.

## Shared changes

- The integration owner integrates new endpoints and the generated output. A domain owner proposes the request, response, errors and limits with the endpoint. Generated files are regenerated, never edited.
- The storage owner orders migrations. Every migration states its upgrade behavior.
- The frontend owner integrates components, tokens, navigation and locale catalogs. English and German keep the same keys.

## Copying from the siblings

Copy Holocron code where the briefing says so, then adapt it. Record the source path and revision in the commit message. Remove analytics- or monitoring-specific code rather than leaving it unused. Keep the Kit license notices. Rename `holocron`, `v1per` and their env prefixes everywhere. V1Per code is copied under MIT per [0009](decisions/0009-v1per-relicensing.md), and Holocron is preferred where both have it. Do not keep absolute paths to Mike's machine in code or docs.

## Parallel work

- One worktree and task branch per implementing subagent, under `.claude/worktrees/`.
- Each worktree uses its own `CARGO_TARGET_DIR`. Check free disk before starting parallel builds.
- Task branches merge into one integration branch. Worktrees and merged branches are removed at closeout, and nothing is left only in a worktree.

## Decisions

Write a short record under `docs/decisions/` for a choice that affects several modules: problem, constraints, choice, rejected alternatives, consequences, affected contracts and a status line. Relaxing scope, targets, security defaults or retention is Mike's decision. Add it to the open decisions in the milestone index.

For a failing gate, report the failing workload, the evidence for the root cause, and alternatives that keep the requirements. Mark dependent work gated and continue with independent work.

## Testing

- The MIME fixture corpus from milestone 01 is used for parsing and extraction correctness. A separate generated workload from `crates/workload` is used for capacity.
- Test through real interfaces: SMTP tests open real TCP sessions with `lettre` and a raw socket client, and API tests call the router over HTTP. Storage tests use a real SQLite file in a temp dir.
- Use the `dev-clock` feature for retention, wait timeouts and day grouping.
- Run focused tests for the changed paths, then the export drift check.
- Before closing a visual milestone, inspect the changed screens in dark and light at 1440, 1024, 768 and 390px. Exercise the keyboard, focus, menus, empty and error states and horizontal overflow, and store screenshots with the evidence report.

## Completion report

Each task handoff states:

- Behavior delivered and files changed.
- Interface, migration or contract changes.
- Checks run and their outcomes, including failed or unavailable checks.
- Evidence locations and fixture or source revisions.
- Remaining work and the next task that consumes this result.

A milestone closes only when every acceptance criterion has evidence. Set its status and link the evidence in the index. A task with placeholders, disabled required controls, skipped fixtures or unresolved failures stays in progress.

Commits outside task branches, pushes, releases and anything that sends mail to a real relay need Mike's go.
