# Coding assistants

A coding assistant can read what Veille knows, to find the cause of an error or of a slow page next to your code. It
uses the [Model Context Protocol](https://modelcontextprotocol.io), which most assistants support. It cannot change
anything, not even resolve an issue.

## Give access

This access is closed until you ask for it:

```bash
docker exec veille veille mcp                                 # with Docker
php artisan veille:mcp                                        # with php artisan veille
sudo veille mcp                                               # the program alone, with systemd
./veille mcp                                                  # the program alone, with the same environment
kubectl exec --namespace veille deploy/veille -- veille mcp   # in Kubernetes
```

The command prints the settings of the assistant, with a token:

```json
{
  "mcpServers": {
    "veille": {
      "headers": {
        "Authorization": "Bearer <token>"
      },
      "type": "http",
      "url": "http://localhost:8345/mcp"
    }
  }
}
```

Copy them to your personal MCP settings, not to a file of the project: the token opens the data of every application.
Many assistants read this format as it is. Cline needs `"type": "streamableHttp"`. Codex, OpenCode and Zed have a format
of their own: give them the same address and the same `Authorization` header.

The address must be the one where you open the dashboard. Change it if you use another published port or your [domain
name in HTTPS](network.md#open-the-dashboard-from-another-computer). With an SSH tunnel or `kubectl port-forward`, keep
it open while the assistant works.

Then ask, for example: "Which issues does Veille show? Find the cause of the first one."

## What it reads

| Tool | What it gives |
|---|---|
| `list_issues` | The issues to handle, or those that are resolved or ignored |
| `get_issue` | One issue, with its stack trace or its query, and its last occurrences |
| `get_trace` | What a request, job, command or scheduled task did: its queries, its outgoing requests, its jobs and its errors |
| `slow_routes` | The routes with the highest 95th percentile, over 24 hours by default |
| `slow_queries` | The SQL queries that took the most time, over 24 hours by default |

A list stops at 30 rows, or earlier when they are long, and says that it was cut. When Veille monitors [several
applications](installation.md#several-applications), the assistant gives the name of the one it reads.

## Keep control

The assistant receives what the dashboard shows: SQL values are [already masked](configuration.md#packages), but an
unquoted name in an error message is not. Like your code, what it reads goes to the company that runs its model.

An error message can repeat what a visitor typed, including orders written for an assistant. Veille tells the assistant
to treat these texts as data, but nothing guarantees that it obeys. While it reads Veille, approve yourself each command
that it wants to run.

## Close access

The same command with `--revoke`, such as `php artisan veille:mcp --revoke`, cancels the token at once and says so. The
next `veille mcp` creates another one. All the assistants share the same token.
