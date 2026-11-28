# Mailroom development handoff

Build Mailroom, a local mail-testing server in Rust with an embedded Vue UI. It is for developers and coding agents who need to see, wait for and check the mail their apps send. It replaces Mailpit in day-to-day use, takes its features and builds them its own way, and adds project inboxes, a wait and assert API, link and code extraction and an MCP server.

Nothing is built yet. The architecture, UI and workflow come from Mike's Holocron and V1Per projects and are adapted here.

## Read in this order

1. [Technical briefing](technical-briefing.md): scope, architecture, storage, security, targets and release.
2. [Mail model](contracts/mail-model.md): ingest, inbox routing, parsing, extraction, tags and retention.
3. [API contract](contracts/api.md): REST resources, search language, wait and assert, live events and MCP tools.
4. [Milestone index](milestones/README.md): dependency order, parallel work, open decisions and the briefs.
5. [Development workflow](development-workflow.md): roles, ownership, shared changes and completion evidence.
6. [Design rules](design.md): the visual rules on top of the siblings' design documents.
7. [Decisions](decisions/): the records behind the briefing. Read the ones your milestone links.

## Requirements that drive the design

| Constraint | Consequence |
| --- | --- |
| A tool that runs on every developer's laptop | One binary with the web build embedded. No Docker, Node or external database needed to run it ([0001](decisions/0001-single-binary.md)). |
| Small and fast | Lean targets for memory, ingest and search, measured on an M1 Pro. SQLite with FTS5, compressed raw messages, streaming MIME parsing ([0003](decisions/0003-storage.md)). |
| Several apps share one instance | The SMTP username picks the inbox, and inboxes are created on first use ([0004](decisions/0004-inbox-routing.md)). |
| Tests and agents read mail as well as people | A resource REST API with generated OpenAPI, a long-poll wait and assert, and MCP over HTTP plus a stdio bridge ([0002](decisions/0002-rest-api.md), [0006](decisions/0006-mcp.md)). |
| Captured mail can hold real customer data | Localhost by default, a token for any other bind, and mail leaves only through an explicit release ([0005](decisions/0005-network-exposure.md)). |
| Holocron and V1Per are the template | Copy their workspace layout, SSE live layer, Kit-based UI, release script and doc-driven delivery. |

## References

Pinned in [sources/manifest.json](../sources/manifest.json):

- **Holocron** at `b606ff38`: the workspace, protocol export, SSE live layer, Kit UI and design documents (MIT, Coder's Cantina). Agents on Mike's machine read it at its local checkout. Its `docs/ux-v2/design.md` and `docs/kit-implementation.md` are the base of [design.md](design.md).
- **V1Per** at `fc5aadc4`: the newer variant of the same template. It covers the release script, CI, the topic log behind SSE and the shell layout. It is AGPL-3.0. Mike relicenses the pieces Mailroom copies to MIT ([0009](decisions/0009-v1per-relicensing.md)).
- **Mailpit** v1.34.0 at `1f9bc21b`: the behavior reference for features (MIT). Borrow behavior and test cases, not its API or code.
- **caniemail**: the dataset behind the HTML check, pinned at commit cb8109c (hteumeuleu/caniemail, 2026-09-16), MIT licensed. The data is the `_features` front matter, and embedding it needs the MIT notice shipped with the binary.

## Evidence and status

Reports go under `docs/evidence/` as `mNN-<slug>.md`, with screenshots in `docs/evidence/mNN/`. A report states the source revision, command, fixture, machine, versions, result and what was not verified. Real mail, relay credentials and large workloads stay outside Git.
