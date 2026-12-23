# Coding assistants

A coding assistant can read what Veille knows, to find the cause of an error or of a slow page next to your code. It
uses the [Model Context Protocol](https://modelcontextprotocol.io), which most assistants support. It cannot change
anything, not even resolve an issue.

## Give access

This access is closed until you ask for it:

```bash
docker exec veille veille mcp                                 # with Docker
php artisan veille:mcp                                        # with php artisan veille
sudo veille mcp                                               # the program alone, with the same environment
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

Copy them to the MCP settings of your assistant. The documentation of each one names its file, and sometimes another
key: in Visual Studio Code, `mcpServers` is `servers`. The token opens your data, so keep this file out of Git.

Then ask, for example: "Which issues does Veille show? Fix the first one."

If Veille runs on a server, use the [SSH tunnel](network.md#open-the-dashboard-from-another-computer) of the dashboard,
or replace `http://localhost:8345` with your domain name in HTTPS.

## What it reads

| Tool | What it gives |
|---|---|
| `list_issues` | The issues to handle, or those that are resolved or ignored |
| `get_issue` | One issue, with its stack trace or its query, and its last occurrences |
| `get_trace` | What a request, job, command or scheduled task did: its queries, its outgoing requests, its jobs and its errors |
| `slow_routes` | The routes with the highest 95th percentile |
| `slow_queries` | The SQL queries that took the most time |

Each list stops at 30 rows. When Veille monitors [several applications](installation.md#several-applications), the
assistant gives the name of the one it reads.

The assistant receives what the dashboard shows: SQL values are [already masked](configuration.md#packages), but an
unquoted name in an error message is not. Like your code, what it reads goes to the company that runs its model.

An error message can also repeat what a visitor typed, including text written to mislead an assistant. Veille tells it
to treat these texts as data. Still, read what it proposes before you accept it.

## Close access

The same command with `--revoke`, such as `php artisan veille:mcp --revoke`, cancels the token at once. The next
`veille mcp` creates another one. All the assistants share the same token.
