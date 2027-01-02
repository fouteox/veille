# Alerts

Veille sends its alerts to a webhook, an email address or both, given in [its settings](configuration.md#veille). There
is no threshold to set.

```bash
# Slack, Mattermost or Rocket.Chat. For Discord, add "/slack" to the end of the URL.
VEILLE_ALERT_WEBHOOK=https://hooks.slack.com/services/...
# Email needs both settings. The SMTP account that sends the emails of your application works too.
VEILLE_ALERT_EMAIL=you@example.com
VEILLE_ALERT_SMTP=smtps://user:password@smtp.example.com:465
# Where you open the dashboard, for a link to the issue in each alert.
VEILLE_PUBLIC_URL=https://veille.example.com
```

Any other service that accepts `{"text": "..."}` works as a webhook. Its certificate must come from a public authority,
and so must that of the mail server. Veille does not use a proxy to reach them.

With port 587, write `smtp://`. Encode the special characters of the user and the password: `%40` for `@`, `%23` for
`#`, `%2F` for `/`, `%3A` for `:`, `%3F` for `?`, `%25` for `%`. In a Compose file, also write `$$` for `$`. The sender
is `VEILLE_ALERT_FROM`, or else the SMTP user if it is an email address, or else the recipient.

[Restart Veille](configuration.md#apply-a-change), then send a test message with one of these commands. If it cannot be
sent, the command prints the reason:

- with Docker, `docker exec veille veille test-alerts`;
- with `php artisan veille`, `php artisan veille:test-alerts`;
- with the program alone, `veille test-alerts`, with the same settings;
- in Kubernetes, `kubectl exec --namespace veille deploy/veille -- veille test-alerts`.

| Alert | When it is sent | When it ends |
|---|---|---|
| New issue, or resolved issue that came back | An error reported or logged by the application, a failed job, command or scheduled task, a 5xx response, or a scheduled task that did not run and is not due again within the hour. At most one message every 5 minutes, for all the new issues together | You resolve or ignore the issue |
| Too many errors | At least 10 errors in the current minute and the five before it, and at least 10% of requests failing. Jobs and scheduled tasks each have their own alert | Fewer than 5% fail |
| Scheduler stopped | A scheduled task is five minutes late, and the scheduler has not run since: `schedule:run` in Laravel, the worker of the schedule in Symfony | The scheduler runs again |
| No more requests, or no more jobs | Nothing for at least 15 minutes, when at least 20 were expected from the same time in previous weeks. Needs a week of history | A new request or job arrives |
| Disk almost full | Veille has stopped writing events. The alerts about the scheduler and the lack of requests or jobs are paused in the meantime | There has been enough free space for five minutes |

Those about too many errors, the scheduler and the lack of requests or jobs start at most once every 5 minutes each.
Their end is always announced at once.

When Veille monitors several applications, each has its own alerts, and the message begins with `Veille:` and its name,
such as `Veille: [Shop]`. Only the alert about the disk is for all of them.

The message about an issue holds its error, [masked](configuration.md#masking-of-messages), its route, job or command,
and the number of users that it affects. The service that receives it keeps its own copy.

A message that could not be sent is tried again for 24 hours. If the service refuses only this one, the next ones leave
without waiting for it. When you change the address of a channel, the messages still waiting go to the new address.

## Resolve an issue

When an issue is fixed, click "Resolve". If it happens again, it comes back to the list, with an alert if it is an error
or a missed task. "Ignore" stops its alerts for good. "Erase", on its page, removes it with [everything it
left](personal-data.md#answer-a-request).

If the fix is not online yet, open the issue and click "Resolve at next deployment". It then comes back only if it
happens in a version that Veille had not seen before your click. An old server that still answers, or a return to an
earlier version, does not bring it back.

- This button needs the [version of the application](configuration.md#packages), `VEILLE_RELEASE`, which must change
  with each deployment. In PHP, it is by default the commit seen by the last `composer install`: if you deploy without
  this command, set `VEILLE_RELEASE` yourself, or the issue will never come back. An error without a version always
  brings the issue back.
- A missed task does not have this button.
- If the new version has already run something, wait until it has replaced the old one everywhere, then click "Resolve".
  For a slow route, [the 5%](#what-sends-no-alert) count every server: it can come back while old servers still answer.

## When Veille itself stops

Create a "heartbeat" check in a monitoring service, such as Healthchecks.io, Better Stack or Uptime Kuma (a "Push"
monitor), on another machine than Veille. Give Veille the address of this check. With HTTPS, its certificate must also
come from a public authority:

```bash
VEILLE_HEARTBEAT_URL=https://hc-ping.com/...
```

Veille then calls this address about once a minute, as long as it can read and write its data. The service tells you when
the calls stop: Veille or its machine is stopped, its network is down, or it can no longer store the events it receives.
In the service, choose a period of one minute and a tolerance of five minutes, which leaves time for an update.

## What sends no alert

- Slow routes and N+1 queries. They become issues when they happen five times in 24 hours. For a route, more than 5% of
  its requests must also take over a second.
- A queue that grows. In Laravel for PHP, schedule
  [`queue:monitor`](https://laravel.com/docs/queues#monitoring-your-queues) and log an error when it fires `QueueBusy`:
  the error becomes an issue, with its alert. Resolve it to be alerted the next time.
- A task that the framework skips because of a condition, an overlap or another server. It is not a missed task.
- The error rate of jobs and scheduled tasks that last more than six minutes. From about four minutes, this alert is
  not reliable: they count in the minute when they started, but Veille only knows them once they end. Their errors are
  still issues.
