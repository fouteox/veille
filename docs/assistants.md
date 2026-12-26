# Coding assistants

A coding assistant can read what Veille knows, to find the cause of an error or of a slow page next to your code. It
uses the [Model Context Protocol](https://modelcontextprotocol.io), which most assistants support. It cannot change
anything, not even resolve an issue.

## Give access

This access is closed until you open it with one of these commands:

- with Docker, `docker exec veille veille mcp`;
- with `php artisan veille`, `php artisan veille:mcp`;
- with the program alone, `veille mcp`, with the same settings, and `sudo` under systemd;
- in Kubernetes, `kubectl exec --namespace veille deploy/veille -- veille mcp`.

If the settings of Veille are in `/etc/veille.env`, [give this file to the command](installation.md#the-program-alone).

The command prints the settings of the assistant, with a token:

```json
{
  "mcpServers": {
    "veille": {
      "headers": {
        "Authorization": "Bearer <token>"
      },
      "type": "http",
      "url": "http://127.0.0.1:8345/mcp"
    }
  }
}
```

Copy them to your personal MCP settings, not to a file of the project: the token opens the data of every application.
Many assistants read this format as it is. Cline needs `"type": "streamableHttp"`. Codex, OpenCode and Zed have a format
of their own: give them the same address and the same `Authorization` header.

The address must be the one where you open the dashboard. Change it if you use another published port,
[Tailscale or a domain name](network.md#open-the-dashboard-from-another-computer). With an SSH tunnel or `kubectl
port-forward`, keep it open while the assistant works.

If your secrets are managed elsewhere, choose the token yourself with
[`VEILLE_ASSISTANT_KEY`](configuration.md#veille), and write these settings with it. `veille mcp` is then not needed.

An access proxy that asks people to sign in stops the assistant. Let it through for `/mcp` only, with a credential made
for programs, such as a [service
token](https://developers.cloudflare.com/cloudflare-one/access-controls/service-credentials/service-tokens/) of
Cloudflare Access: add its two headers next to `Authorization`.

Then ask, for example: "Which issues does Veille show? Find the cause of the first one."

## What it reads

| Tool | What it gives |
|---|---|
| `list_issues` | The issues to handle, or those that are resolved or ignored |
| `get_issue` | One issue, with its stack trace or its query, the log before its last error, and its last occurrences |
| `get_trace` | What a request, job, command or scheduled task did: its queries, its outgoing requests, its jobs, its errors and the log before them |
| `slow_routes` | The routes with the highest p95 (95% of their requests are faster), over 24 hours by default |
| `slow_queries` | The SQL queries that took the most time, over 24 hours by default |

A list stops at 30 rows, or earlier when they are long, and says that it was cut. When Veille monitors [several
applications](installation.md#several-applications), the assistant gives the name of the one it reads.

## Keep control

The assistant receives what the dashboard shows, except [the whole log](configuration.md#the-whole-log): it only reads
the lines before an error. SQL values, and the emails, most tokens and the quoted values of error messages and of the
lines of the log, are [already masked](configuration.md#packages). A name without quotes is not, unless you set
`VEILLE_MASK_MESSAGES`. Like your code, what it reads goes to the company that runs its model.

An error message, or a line of the log, can repeat what a visitor typed, including orders written for an assistant.
Veille tells the assistant to treat these texts as data, but nothing guarantees that it obeys. While it reads Veille,
approve yourself each command that it wants to run. To let it work while nobody watches, follow the [recipe of the
nightly fixes](nightly.md), which limits what it can do.

## Close access

The same command with `--revoke`, such as `php artisan veille:mcp --revoke`, cancels the token at once and says so. The
next `veille mcp` creates another one. A token chosen with `VEILLE_ASSISTANT_KEY` works until you change or remove this
setting and restart Veille.

All the assistants share the same token. It has no end date, and Veille keeps no log of what they read. It is in the
data folder, unless you chose it: after you restore a backup, revoke it again if you had revoked it since.
