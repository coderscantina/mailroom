# MCP for coding agents

Mailroom has an MCP server, so an agent that tests a sign-up flow can wait for the mail and read its code or link itself. There are two ways to connect:

- **HTTP:** the server speaks streamable HTTP at `http://127.0.0.1:8025/mcp`. Use it for clients that take a URL.
- **stdio:** `mailroom mcp` starts as a child process of the client and relays MCP to a running server. Use it for clients that only start commands. It never opens the database, so `mailroom serve` has to be running.

Start the server first: `mailroom serve`.

## Token

On `127.0.0.1` there is no token. When the server runs with a token (`--token-file` or `MAILROOM_TOKEN`, required for any other bind address), the HTTP endpoint needs the header `Authorization: Bearer <token>`. The stdio bridge reads the token from `--token-file` or the `MAILROOM_TOKEN` variable, and `--url` or `MAILROOM_URL` names the server.

## Claude Code

HTTP, from the shell:

```sh
claude mcp add --transport http mailroom http://127.0.0.1:8025/mcp
claude mcp add --transport http mailroom http://127.0.0.1:8025/mcp --header "Authorization: Bearer $MAILROOM_TOKEN"
```

stdio: `claude mcp add mailroom -- mailroom mcp`. Or in a project's `.mcp.json`:

```json
{
  "mcpServers": {
    "mailroom": {
      "type": "http",
      "url": "http://127.0.0.1:8025/mcp",
      "headers": { "Authorization": "Bearer ${MAILROOM_TOKEN}" }
    }
  }
}
```

```json
{
  "mcpServers": {
    "mailroom": { "command": "mailroom", "args": ["mcp", "--url", "http://127.0.0.1:8025"] }
  }
}
```

## Cursor

In `.cursor/mcp.json` in the project, or `~/.cursor/mcp.json` for every project:

```json
{
  "mcpServers": {
    "mailroom": {
      "url": "http://127.0.0.1:8025/mcp",
      "headers": { "Authorization": "Bearer ${env:MAILROOM_TOKEN}" }
    }
  }
}
```

or the stdio form `{ "mcpServers": { "mailroom": { "command": "mailroom", "args": ["mcp"] } } }`. Leave out `headers` when there is no token.

## Codex

In `~/.codex/config.toml`:

```toml
[mcp_servers.mailroom]
command = "mailroom"
args = ["mcp"]
```

For HTTP, use `url = "http://127.0.0.1:8025/mcp"` and, with a token, `bearer_token_env_var = "MAILROOM_TOKEN"` instead of `command` and `args`. Or: `codex mcp add mailroom -- mailroom mcp`.

> Verified: the server's HTTP endpoint and the `mailroom mcp` bridge, with a JSON-RPC handshake and a tool call (see below). Not verified: the exact config keys of Claude Code, Cursor and Codex. They follow each client's documentation as we know it, and the clients change. If one fails, check the client's current MCP docs, and use `mailroom mcp` as the stdio command, which every client supports.

## Tools

| Tool | What it does |
| --- | --- |
| `list_inboxes` | Inboxes with message and unread counts |
| `search_messages` | Find messages with a [search query](search.md), newest first (`query`, `inbox?`, `limit?`) |
| `get_message` | One message by id or `latest`, with the bodies you ask for in `include` (`text`, `html`, `headers`, `raw`). Bodies are cut at 16,000 characters by default |
| `wait_for_message` | Wait for the next matching mail (`inbox`, `query?`, `since?`, `timeout_seconds?`, `extract?`). Waits 30 s by default, 120 s at most |
| `get_links` | The links of a message, with their kind (`reset`, `verify`, `sign-in` and so on) |
| `get_code` | The one-time codes of a message, primary first |
| `delete_messages` | Delete an inbox's messages, all or those matching a query |
| `release_message` | Send a message to a real mailbox through the [relay](config.md#relay). Listed only when `config.toml` has a `[relay]` table |

`wait_for_message` counts only mail that arrives after the call by default. If the mail may be there already, pass `since` such as `2m`. Failures an agent can fix, such as a bad query or a timeout, come back as a tool result with `isError` and a text that says what to try next.

The full parameters and results are in the [API contract](../contracts/api.md#mcp-tools).

## A prompt to try

> Sign up on http://localhost:3000 as ada@example.com, then use Mailroom to read the verification code from the `shop` inbox and finish the sign-up.
