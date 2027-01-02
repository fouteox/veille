# Personal data

Veille runs on your servers and sends nothing to its authors. It masks what it recognizes, but some personal data can
still reach it. This page says which, where it goes and how to erase it. It is not legal advice.

## What Veille keeps

| Data | When | How long |
|---|---|---|
| A fingerprint of the signed-in user, computed from their identifier with the key of the application | Always. In Rust, [if you ask for it](laravel-rust.md#count-affected-users) | With each request and job, the retention. With an issue, 90 days after its last occurrence |
| The message of an error, [masked](configuration.md#masking-of-messages): a name without quotes stays visible | Unless `VEILLE_MASK_MESSAGES=true` | With the error, the retention. With an issue, 90 days after its last occurrence |
| The last 20 lines of the log before an error, masked in the same way | Unless `VEILLE_MASK_MESSAGES=true` | The retention |
| [The whole log](configuration.md#the-whole-log), where numbers up to eight digits, such as that of a user, also stay visible | With `VEILLE_LOGS=true` | The retention |
| The name of the server, and those of the routes, queues, commands and tasks, which your code chooses | Always | Up to 90 days after their last use, or after the last date when a task was due |

The retention is `VEILLE_RETENTION_DAYS`, 7 days by default, and the current day. Your [backups](maintenance.md#back-up)
keep their own copy.

The packages do not send the IP address of visitors, their browser, cookies, headers, the parameters of an address, the
content of requests and responses, or the values of SQL queries.

The fingerprint names nobody, but whoever has the key of the application and its list of users can find the person. The
GDPR calls such data pseudonymous, and [still considers it personal](https://eur-lex.europa.eu/eli/reg/2016/679/oj).

## Where it goes

Nowhere, until you ask for it:

- **[Alerts](alerts.md)** send the message of an error, its route, job or command, and the number of affected users to
  your webhook or your mail server.
- **[Coding assistants](assistants.md)** send what they read to the company that runs their model. With the [nightly
  fixes](nightly.md), GitHub also keeps it in its logs, for 90 days by default.
- **An issue that you create** on GitHub or GitLab holds the message and the stack trace. The service receives them as
  soon as the form opens.

The fingerprint also travels with the jobs and the messages that a request sends, in the queue of your application. In
Go, if you set a propagator of OpenTelemetry, it leaves in the `tracestate` header of the requests to other services.

## Answer a request

To find what concerns a person, search their number in the Log screen if `VEILLE_LOGS=true`, then look for their name in
the messages of the issues, including those that are resolved or ignored. An issue shows the message of its last
occurrence, and its page the last 20: the name can also be in an older one.

Open each of these issues, then choose "Erase". Veille erases it with all its occurrences, whoever they are about:
their messages, stack traces, details, fingerprints and lines of the log. This cannot be undone. If the same error
happens again, it is a new issue. "Resolve" and "Ignore" erase nothing.

An alert about issues that was still waiting to be sent goes as well, and Veille tells the other issues again without
this one.

The text also leaves the files, which Veille writes again one by one. Beyond [what it always leaves
free](limits.md#lost-events), this takes twice the size of the largest one on the disk. Without this room, or if a
long read uses a file, the issue leaves the screens, but Veille writes `an erasure is not over` in its log and tries
again until it succeeds.

What stays:

- **The numbers** of requests, jobs and errors, which are about nobody.
- **What the other requests and jobs of this person left**, including the jobs that an erased request sent: their
  fingerprint and, with `VEILLE_LOGS=true`, their lines of the log. They go at the end of the retention, or [with their
  day](#erase-a-day).
- **The other issues of this person**, with their message and their fingerprint, until 90 days after the last
  occurrence. A single request can have several: an error and a repeated query, for example.
- **What your application sends during the erasure or later**: the same error then makes a new issue.
- **What already left Veille**: the alerts, the issues created on GitHub or GitLab, and your backups. Write down which
  issues you erase, without naming the person, to do it again if you restore a backup.
- **The [`.damaged` files](limits.md#lost-events)**, which Veille no longer reads: delete them yourself.

### Erase a day

First stop Veille, then go to its [data folder](maintenance.md#back-up) as the user who runs it. With Docker, open this
folder in another image, because that of Veille has no shell:

```bash
docker stop veille
docker run --rm --interactive --tty --volumes-from veille --workdir /var/lib/veille alpine
```

The file of a day is named after the number of days since 1970, in UTC:

```bash
rm days/$(( $(date -u -d 2026-12-29 +%s) / 86400 )).db*
```

The issues, the alerts not sent yet and the hourly totals stay. These files are those of the first application. Those of
another one are in `applications/<number>`, as its [removal](maintenance.md#uninstall) explains. Then start Veille
again.

## Keep less

- In the log, write the number of a person rather than their name, and put the rest in the data of the line, where any
  other text is masked.
- If your messages often name people, set `VEILLE_MASK_MESSAGES=true`.
- Lower `VEILLE_RETENTION_DAYS`.
- Whoever has the password sees everything, and Veille does not record who read what. If you need to know, put a [proxy
  that asks people to sign in](network.md#with-a-domain-name) in front of the dashboard.
