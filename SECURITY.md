# Security policy

## Supported versions

Only the latest version receives security fixes.

## Report a vulnerability

Please do not open a public issue. Send a [private report](https://github.com/fouteox/veille/security/advisories/new)
with what an attacker can do and how to see it. You will get an answer within a week, and credit in the advisory if you
want it.

## What Veille protects

- **Your data.** The package masks values before they leave the application. A value that reaches Veille without its mask
  is a vulnerability.
- **The dashboard.** It listens on the machine only, asks for a password, and must be exposed through a proxy with TLS.
- **The relays.** They use HTTPS with a certificate authority of their own, and a key that can write but not read.
- **The coding assistants.** Closed until someone asks for them. Their token reads but cannot change anything, and a
  command revokes it.
- **The machine.** Started as root, the program switches to an unprivileged user before it receives anything.

Any account of the machine can write to the socket of Veille, as to `/dev/log`. It can send false events, or so many
that Veille loses those of the applications, but it can read nothing: this is a choice, not a vulnerability.

## Check what you install

The binaries, the image and the chart are built by GitHub Actions, with a provenance signed by
[Sigstore](https://www.sigstore.dev):

```bash
gh attestation verify oci://ghcr.io/fouteox/veille:latest --repo fouteox/veille
gh attestation verify oci://ghcr.io/fouteox/charts/veille:<version> --repo fouteox/veille
gh attestation verify storage/veille/veille-<version> --repo fouteox/veille   # with php artisan veille
gh attestation verify veille --repo fouteox/veille                            # the program alone
```
