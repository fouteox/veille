# Alerts

Veille sends alerts as soon as it has a channel, a webhook or an email address. There is no threshold to set.

```bash
# Slack, Mattermost or Rocket.Chat. For Discord, add "/slack" at the end of the address.
VEILLE_ALERT_WEBHOOK=https://hooks.slack.com/services/...
# The server and the account that already send the emails of the application are fine.
VEILLE_ALERT_EMAIL=you@example.com
VEILLE_ALERT_SMTP=smtps://user:password@smtp.example.com:465
```

For a server on the port 587, write `smtp://`. In the user and the password, encode the special characters: `%40` for `@`,
`%23` for `#`, `%2F` for `/`, `%3A` for `:`, `%25` for `%`. The sender is the user when it is an address, or else the
recipient. `VEILLE_ALERT_FROM` gives another one.

[Restart Veille](configuration.md#apply-a-change), then send a test message, which says what is wrong:

```bash
php artisan veille:test-alerts      # or: docker exec veille veille test-alerts
```

| Alert | Starts | Ends |
|---|---|---|
| New issue, or issue that came back | An exception, a `Log::error`, a job, command or scheduled task that failed, a 5xx response, or a scheduled task that did not run. One message every 5 minutes at most, which gathers them | You mark it as resolved |
| Too many errors | In 5 minutes, at least 10 errors and one request out of ten. Counted apart for the jobs and the scheduled tasks | Less than one out of twenty |
| Scheduler stopped | A scheduled task is five minutes late, and `schedule:run` did not come back | It comes back |
| No more requests, or no more jobs | Nothing for 15 minutes or more, where about twenty used to come at this hour. It needs a week of history | The first one that comes |
| Disk almost full | Veille writes no more events, so the two alerts above wait | There has been room for five minutes |

Slow routes and N+1 queries are on the dashboard, but send nothing. Each one is an issue from its fifth time in 24 hours, and a
route also needs more than one request out of twenty over a second. A message that could not be sent is tried again for 24
hours.
