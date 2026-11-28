# Status

Updated 2026-11-28. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

`main`, freshly initialized with no commits and no remote. No other branches or worktrees.

## Uncommitted work

The kickoff doc set from 2026-11-28: `AGENTS.md`, `CLAUDE.md`, `.gitignore`, `docs/` and `sources/manifest.json`. Waiting for Mike to review and commit.

The inbox design was settled on 2026-11-29 over four rating rounds and is recorded in [design.md](design.md#settled-rules): list and unread rows, the reader header and the phone reader. The throwaway Vue prototype used for the rounds is not in the repo. Milestones 03 and 04 build the real UI from these rules.

## Running

None.

## Waiting on Mike

- Review and commit the kickoff docs, and create `coderscantina/mailroom` on GitHub.
- 4 open decisions in the [milestone index](milestones/README.md#open-decisions). The V1Per relicensing one blocks copying V1Per code in 02 and 03.

## Next

1. [Milestone 01](milestones/01-contracts-fixtures-and-sources.md): settle the contracts, build the fixture corpus, pin the sources.
2. After 01: [02](milestones/02-workspace-storage-and-ingest.md) and [03](milestones/03-web-shell-and-api-export.md) in parallel.
