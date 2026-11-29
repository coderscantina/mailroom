# Implementation milestones

Milestones 01 to 11 are complete. The first public release waits for Mike. Mark a milestone complete only after its acceptance criteria pass and an evidence report is linked here. The [technical briefing](../technical-briefing.md) owns scope, and the [workflow](../development-workflow.md) owns ownership and handoffs.

## Sequence and gates

| ID | Milestone | Dependencies | Owner | Status |
| --- | --- | --- | --- | --- |
| 01 | [Contracts, fixtures and sources](01-contracts-fixtures-and-sources.md) | None | Integration with all owners | Complete: [evidence](../evidence/m01-contracts-fixtures-and-sources.md) |
| 02 | [Workspace, storage and ingest](02-workspace-storage-and-ingest.md) | 01 | Storage and mail | Complete: [evidence](../evidence/m02-workspace-storage-and-ingest.md) |
| 03 | [Web shell and API export](03-web-shell-and-api-export.md) | 01 | Frontend and integration | Complete: [evidence](../evidence/m03-web-shell-and-api-export.md) |
| 04 | [Inbox and reader](04-inbox-and-reader.md) | 02, 03 | Frontend and integration | Complete: [evidence](../evidence/m04-inbox-and-reader.md) |
| 05 | [Extraction, wait and assert](05-extraction-wait-and-assert.md) | 02, 03 | Mail and integration | Complete: [evidence](../evidence/m05-extraction-wait-and-assert.md) |
| 06 | [MCP and CLI](06-mcp-and-cli.md) | 05 | Integration | Complete: [evidence](../evidence/m06-mcp-and-cli.md) |
| 07 | [SMTP auth, TLS and chaos](07-smtp-auth-tls-and-chaos.md) | 02; 04 for the settings UI | Mail and frontend | Complete: [evidence](../evidence/m07-smtp-auth-tls-and-chaos.md) |
| 08 | [Tags, rules and release](08-tags-rules-and-release.md) | 04 | Mail and frontend | Complete: [evidence](../evidence/m08-tags-rules-and-release.md) |
| 09 | [HTML and link checks](09-html-and-link-checks.md) | 04 | Mail and frontend | Complete: [evidence](../evidence/m09-html-and-link-checks.md) |
| 10 | [Distribution](10-distribution.md) | 02, 03 | Integration | Complete: [evidence](../evidence/m10-distribution.md) (the tagged release, signing and the tap wait for the repo) |
| 11 | [Integrated release gate](11-release-gate.md) | 01 through 10 | Integration | Complete: [evidence](../evidence/m11-release-gate.md), with Mike's relaxations (ingest 750 msgs/s, MiB) |

Work runs in five waves, settled with Mike on 2026-11-29: W1 is 01. W2 is 02 and 03. W3 is 04 and 05. W4 is 06, 07, 08, 09 and 10. W5 is 11. The waves run on their own: each implementing subagent gets a worktree and task branch, the branches merge into `integration/wN`, and the wave merges into `main` once its checks pass. A wave that adds UI ends with a rating page for its new surfaces, and anything under 8 is fixed in the next round. Fable at high effort implements 02 and 07, Opus at medium the other milestones.

02 and 03 run in parallel once 01 has settled the contracts and the fixture corpus. 04 and 05 run in parallel once both have landed. 07, 08, 09 and 10 are independent of each other and can run in parallel after their dependencies. 06 follows 05 because its tools wrap wait and extraction. 11 repeats the targets with everything running.

## Open decisions

Waiting for Mike. Remove a line once its record says Adopted.

None.

## Known gaps

Found by agents and waiting for a task. Remove a line when it's fixed.

- The V1Per pin `fc5aadc4` is a local commit not yet pushed to its remote.
- Ingest meets 1,000 msgs/s by 7% on average, with single seconds down to 591. FTS5 on the single writer is the bound. Milestone 11 repeats it with the UI and MCP connected ([m02 report](../evidence/m02-workspace-storage-and-ingest.md#the-ingest-rate)).
