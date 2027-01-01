# Security policy

## Supported versions

Only the latest version receives security fixes.

## Report a vulnerability

Please do not open a public issue. Send a [private report](https://github.com/fouteox/veille/security/advisories/new)
with what an attacker can do and how to see it. You will get an answer within a week, and credit in the advisory if you
want it. Please keep it private until a version fixes it, or for 90 days after your report: you can then publish it,
fixed or not.

## What Veille protects

- **Your data.** The package masks values before they leave the application. A value that reaches Veille without the
  mask that the [configuration](docs/configuration.md#packages) describes is a vulnerability.
- **The dashboard.** It asks for a password. The program listens on its machine only. That of the image can also be
  reached by the other containers of its network. To expose it further, put a proxy with TLS in front of it.
- **The relays.** They use HTTPS with a certificate authority of their own, and a key that can write but not read.
- **The coding assistants.** Closed until someone asks for them. Their token reads but cannot change anything, and a
  command revokes it.
- **The machine.** Started as root, the program switches to an unprivileged user before it receives anything.

Any account of the machine can write to the socket of Veille, as to `/dev/log`. It can send false events, take the [50
places for applications](docs/limits.md#capacity) with false names, or send so many events that Veille loses those of
the applications, but it cannot read them: this is a choice, not a vulnerability.

Root can do more, even in a container that mounts the folder of the socket: it can take the place of Veille there, and
receive the events of the other applications. If several applications share this folder, [mount it
read-only](docs/installation.md#several-applications).

## Check what you install

The binaries, the image and the chart are built by GitHub Actions, with a provenance signed by
[Sigstore](https://www.sigstore.dev). `--signer-workflow` only accepts the workflow that publishes the versions:

```bash
workflow=fouteox/veille/.github/workflows/release.yml
gh attestation verify oci://ghcr.io/fouteox/veille:latest --repo fouteox/veille --signer-workflow $workflow
gh attestation verify oci://ghcr.io/fouteox/charts/veille:<version> --repo fouteox/veille --signer-workflow $workflow

# The program, here with php artisan veille. The program alone is the file that you downloaded.
gh attestation verify storage/veille/veille-<version> --repo fouteox/veille --signer-workflow $workflow
```
