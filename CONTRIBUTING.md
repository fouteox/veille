# Contributing to Veille

Thank you for your help. This project follows a [code of conduct](CODE_OF_CONDUCT.md). For a change that is more than a fix,
please open an issue first.

## Requirements

- Rust, whose version is in `rust-toolchain.toml`: rustup installs it by itself. Some libraries also need a C compiler.
- Node.js 26.
- PHP 8.4 or later with `dom`, `mbstring`, `pcntl`, `pdo_sqlite`, `posix`, `simplexml`, `xml` and `xmlwriter`, and
  Composer 2.
- For the Go package, Go 1.27 and [golangci-lint](https://golangci-lint.run) 2.
- For the integration tests, `redis-server` and PHP-FPM. For the image, Docker. For the chart, [Helm](https://helm.sh).

## Run Veille from its sources

```bash
npm ci --prefix dashboard && npm run build --prefix dashboard
cargo build --release
```

In a Laravel application, take the package from your clone, and name your program in the `.env` file. In a Symfony one,
the file is `.env.local`, and the last command `php bin/console veille`:

```bash
composer config repositories.veille path /path/to/veille
composer require fouteox/veille:@dev
echo 'VEILLE_BINARY=/path/to/veille/target/release/veille' >> .env
php artisan veille
```

With Docker, `docker compose up --build --detach` builds and starts the image.

To work on the dashboard, serve it with the data of a running Veille:

```bash
VEILLE_URL="$(php /path/to/application/artisan veille:url)" npm run dev --prefix dashboard
```

The site shows the pages of `docs/` as they are, and its tests refuse a broken link between them. To read a change
before it is published:

```bash
npm ci --prefix site && npm run dev --prefix site
```

English is the source of the documentation, and `docs/fr/` holds its French translation. The first line of a French page
names the English text that it translates, as Git does. When you change an English page, change the French one too, then
write there what `git hash-object docs/<page>.md` prints: the tests of the site refuse a French page that is behind. Use
the words of the French dashboard, in `dashboard/messages/fr.json`. If you do not write French, say so in the pull
request, and someone else does it before the merge.

The demo of the site is the dashboard itself, built a second time with `dashboard/demo/`, which answers in the page
instead of a server. Its applications are imaginary: never put there what comes from a real one. When an
answer of the API gains a field, `npm run check` fails until the demo gives it too. A new address needs its line in
`dashboard/demo/api.ts`, and a test next to it. The demo also shows the dashboard without a running Veille, at `/demo/`:

```bash
npm run dev --prefix dashboard -- --mode demo
```

## Checks

Install what they use once, from the root:

```bash
composer install
npm ci --prefix dashboard && npm ci --prefix site
npm exec --prefix dashboard -- playwright install --with-deps chromium
npm exec --prefix site -- playwright install --with-deps chromium
cargo build
```

| Where | Fast checks | Everything |
|---|---|---|
| The package, at the root | `composer check` | `VEILLE_BINARY=$PWD/target/debug/veille composer test:integration` |
| The Go package, in `go/` | `golangci-lint run`, `go test ./...` | `VEILLE_BINARY=/path/to/veille/target/debug/veille go test -race ./...` |
| The program and the crate, at the root | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` | `cargo test --workspace` |
| The dashboard, in `dashboard/` | `npm run format -- --check`, `npm run lint`, `npm run check`, `npm test` | `npm run test:e2e`, then `npm run size` |
| The site, in `site/` | `npm run format -- --check`, `npm run lint`, `npm run check` | `npm test` |
| The chart, at the root | `helm lint --strict charts/veille` | |

`composer lint`, `golangci-lint fmt`, `cargo fmt` and `npm run format` fix the style.

When a coding agent runs them, [Laravel PAO](https://github.com/laravel/pao) shortens the output of Pest and PHPStan.
`PAO_DISABLE=1` gives the whole output back. To run the tests in the same order again, add
`--order-by=random --random-order-seed=<seed>`, with the seed that the output shows.

Some integration tests of the package fail while a Veille listens in `/run/veille`: stop it first.

The end-to-end tests send some traffic to a **new** Veille, then read it back. The first command deletes the data of the
previous one. The last one also stops it:

```bash
docker compose down --volumes
docker compose up --build --detach --wait
export VEILLE_SOCKET=/run/veille/events.sock VEILLE_URL="$(docker compose exec veille veille url)"
composer test:e2e
npm run test:e2e --prefix dashboard -- --project server
docker compose down --volumes
```

The CI runs all of this, on each version of PHP and each machine that Veille supports, then in a Kubernetes cluster.
Every night, `.github/workflows/next-versions.yml` also runs the tests of the packages with the next versions of the
frameworks.

## Pull requests

- The title follows [Conventional Commits](https://www.conventionalcommits.org): a pull request becomes one commit,
  which takes its title. `feat`, `fix`, `perf` and `revert` appear in the changelog, and `!` marks a breaking change, as
  in `feat!: …`.
- A new behavior comes with a test that fails without it.
- A change of the [protocol](docs/protocol.md) is made at once: schema and vectors, package, program.
- A new dependency needs a permissive license, and a gain that is worth it.

## Rules of the code

In the packages, which run inside other people's applications:

1. They throw nothing, wait for nothing and log nothing. What is lost is counted.
2. Nothing is computed during the request if it can be after the response.
3. A new value is masked before it is sent. In doubt, all of it is.

Everywhere:

4. Every queue, size and wait has a limit. What is cut, lost or refused is shown.
5. A rule is written in one place. If two languages need it, the vectors of `protocol/` or a test compare them.
6. No abstraction, option or dependency without a second real use or a measured gain.
7. A comment says why. The code says how.

## Releases

[Release Please](https://github.com/googleapis/release-please) keeps a pull request open with the next version and its
changelog, from the titles of the merged pull requests. Merging it builds the binaries and the image, then waits for the
approval of the `release` environment. Once approved, it publishes the image, the chart, the tag that Go reads, the
crates, then the binaries with the tag that Packagist reads. If one of these steps fails, run the failed jobs again,
never all of them: until then, no new version is proposed.

The image of the site has no version. `.github/workflows/site.yml` publishes it after each change of `site/` and after each
release. Its web server has a fixed version, which Dependabot updates in a pull request. It takes the documentation
and the demo of the last release, so that the site never shows what nobody can install yet.
