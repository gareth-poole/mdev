# mdev

Experimental Drupal 11 development on Apple Silicon. One persistent Apple
container per project defaults to PHP 8.4 and MariaDB 11.8 on Debian 13. The project
directory is shared read/write at `/app`. The default document root is `/app/web`.
Use trusted projects and dumps only. The guest can modify your checkout.

## Alpha status

Try this on a disposable checkout first. The database lives inside the
project container. Stopping it preserves the database, but removing the
container deletes it. Export a backup before changing stacks or removing
containers. Use only for local development.

Nginx has been exercised with Drupal 11 on PHP 8.4 / MariaDB 11.8 and
PHP 8.5 / MariaDB 12.3. Other database engines are experimental and have
not passed the same live Drupal checks. First builds need working DNS
inside Apple Container and access to upstream package repositories.

## Homebrew on Apple Silicon

On Apple Silicon with macOS 26+ and Homebrew, install Apple Container
if you don't already have it. The first command is optional if `container`
is already on your PATH.

```sh
brew install container
brew tap gareth-poole/mdev https://github.com/gareth-poole/mdev.git
brew install gareth-poole/mdev/mdev
container system start
mdev doctor
```

Homebrew downloads the precompiled Apple Silicon CLI from
[GitHub Releases](https://github.com/gareth-poole/mdev/releases) and checks
its SHA-256. You do not need Rust, a checkout or a setup script. The tap
tracks alpha releases. The CLI bundles image definitions. Building a missing
container image still needs network access.

If you installed the old local tap, run `brew uninstall mdev/local/mdev`
after tapping the public repository and before installing the new formula.
This removes the old CLI and leaves project containers and databases in place.
If you already use the public tap, run `brew update` and then
`brew upgrade gareth-poole/mdev/mdev`.

To check the installation, run `brew test gareth-poole/mdev/mdev`.

From the root of a disposable Drupal checkout with a `web/` docroot:

```sh
mdev init 8080 nginx --performance
mdev start
mdev composer install
```

The first start builds the selected image if missing. See
[Existing Drupal project](#existing-drupal-project) for database setup.
Use `mdev build nginx` to rebuild the image. Rebuilding does not replace
an existing container. HTTPS is optional and requires mkcert.

For development with Rust installed, run `cargo install --locked --path .`
from a source checkout. The CLI embeds its runtime files.

## Shared HTTPS router (opt-in)

Install mkcert and trust its local CA before using HTTPS. In each new
checkout, run:

```sh
mdev init nginx --router --performance
mdev start
mdev router
```

The project name becomes the hostname, e.g. `https://example.localhost:9443`.
Use the URL printed by start. Set a unique `name` in `.mdev.yaml` if two
projects have the same name. The router tries loopback port 443, then 9443.
It only handles HTTPS. Direct HTTP and HTTPS ports remain available.
Initialization picks free backend ports and saves them in the YAML. Ports
are checked at init time and are not reserved until the container starts.

The first routed start launches a native mdev process. It reads the TLS
ClientHello to select the backend by hostname (SNI) and passes encrypted
traffic through to the site's own TLS server. Unknown hostnames are rejected.
There is no extra VM, root process or shared private key. Use `mdev stop`
to unregister a site. After the last stop, the worker exits within about
one second. Stopping containers externally does not update routes.

To opt in an existing HTTPS project, add `router: true` and run `mdev start`.
To opt out, stop it with mdev and change the setting to false. Existing
containers keep their port bindings. If they already share 8080/8443, they
cannot run together until recreated on separate ports. Back up databases
first and use separate checkouts to avoid losing the originals.

### Optional port 443 on macOS

When macOS restricts port 443, the shared 9443 fallback works without
administrative changes. For port-free URLs, an experimental launchd service
can reserve 127.0.0.1:443 on behalf of one user. This requires an available
port 443 and admin access. Stop routed projects first. Generate the plist
as your regular user, review the username and executable, and only install
it if the destination does not already exist.

```sh
mdev router plist > dev.mdev.router.plist
plutil -p dev.mdev.router.plist
sudo install -o root -g wheel -m 644 dev.mdev.router.plist /Library/LaunchDaemons/dev.mdev.router.plist
sudo launchctl bootstrap system /Library/LaunchDaemons/dev.mdev.router.plist
```

Start a routed project and check `mdev router`. The worker runs as the
configured user. The system keeps the socket reserved even when idle.
To release the port, stop routed projects and remove the service you installed:

```sh
sudo launchctl bootout system /Library/LaunchDaemons/dev.mdev.router.plist
sudo rm /Library/LaunchDaemons/dev.mdev.router.plist
```

### Measure router cost

Build with `cargo build --release --locked`, stop any mdev router, then run
`python3 tests/router.py` with OpenSSL installed. It uses two temporary TLS
sites and an isolated HOME. It alternates 200 fresh HTTPS connections per
path, tests unregistered hostnames, and reports peak RSS and a 30-second
idle CPU estimate including startup and shutdown. Raw samples go to
`target/router.json`. This isolates the proxy from Drupal and Apple Container.

## Document root

For Drupal projects that serve `public/index.php`, run this from the project root:

```sh
mdev init 8080 nginx --docroot public --performance --https 8443
```

`mdev init` accepts `--docroot public` or `--docroot=public`. Without a flag,
it reads DDEV's `docroot`, then Composer's `extra.drupal-scaffold.locations.web-root`,
then defaults to `web`. The detected or explicit value is saved in
`.mdev.yaml` as `docroot: public`. Use a single real subdirectory, such as
`web`, `public` or `htdocs`. The project root, symlinks and nested paths are
unsupported. Match the directory where Composer scaffolds Drupal. This option
does not move files or change composer.json.

Set the directory before the first start. Existing configurations without
`docroot` keep using `web`. For an existing container, restore its original
configuration or use a separate checkout and port.

## PHP and database selection

An existing project without version settings keeps PHP 8.4 and MariaDB 11.8,
even when a nearby DDEV configuration specifies different versions. Set these
options before creating a container. Example for a new checkout:

```yaml
name: example
port: 8080
server: nginx
performance: true
php_version: "8.5"
database:
  type: mariadb
  version: "12.3"
```

`mdev init` copies supported `php_version`, `database.type` and
`database.version` values from `.ddev/config.yaml`. CLI options override them.
For example, `mdev init 8080 nginx --php 8.4 --database mysql:8.4`.
Use simple scalars and the nested block above. Inline YAML mappings, anchors
and override files are not interpreted.

| Type | Accepted versions (default first) | Drupal connection in guest |
| --- | --- | --- |
| mariadb | 11.8, 10.11, 11.4, 12.3 | mysql at 127.0.0.1:3306 |
| mysql | 8.4, 8.0 | mysql at 127.0.0.1:3306 |
| postgres | 17, 16, 18 | pgsql at 127.0.0.1:5432 |
| sqlite | 3 | sqlite at /home/dev/db.sqlite |

PHP options are 8.4, 8.3 and 8.5. Check the project's Drupal and Composer
requirements. Non-default image combinations are experimental. They depend
on the upstream ARM64 packages or images being available. Alternative builds
can use Sury PHP, MariaDB, PostgreSQL and official MySQL repositories/images.
Builds verify the selected versions and PHP driver. Each combination is cached
separately and runs just one database in the project container. SQLite runs
without a server. The first build requires network access and extra disk space.
Use `mdev build` from the project to prebuild its configuration.

Changing YAML does not migrate an existing database. On a mismatch restore the
old values and run `mdev export-db backup.sql.gz` from the original container.
Exports require a new filename and support .sql and .sql.gz. Use a separate
checkout and a different port for the new container. Import a compatible SQL
dump with `mdev import-db backup.sql.gz`. Import does not drop the database
first. SQL can change existing data. Do not treat SQL dumps as portable across
different engines. Imports do not modify Drupal settings.

Run `./tests/stack.py 8.5 mariadb:12.3` to check an isolated Nginx project
on port 18087, including a compressed SQL round trip, restart and PHP check.
The stopped test project and database are retained. For CLI-only timing run
`python3 tests/config_cost.py /absolute/path/to/old/mdev` after building the
release binary. This uses a stub runtime and measures no database queries.

## Performance mode and HTTPS

For a new Drupal project with mkcert installed and trusted locally:

```sh
mdev init 8080 nginx --performance --https 8443
mdev start
mdev composer install
mdev drush cr
```

Configure the local database before running Drush. For a fresh install use
`mdev drush site:install minimal --db-url=mysql://db:db@127.0.0.1/db` on an
empty local database. Site installation can replace existing tables.

- `init` reads top-level `name`, `docroot` and `webserver_type` values from
  `.ddev/config.yaml`, and checks Composer requirements and scaffold web root.
  An explicit server wins. Nginx-FPM maps to nginx and Apache-FPM maps to
  Apache with mod_php. No DDEV database, settings or add-ons are imported.
  The document root and versions are read once at init.
- `--performance` mounts anonymous Linux volumes over `vendor`, `<docroot>/core`
  and `<docroot>/sites/default/files/php`. The unmodified host view is available at
  `/host`. Custom modules, themes, settings and uploads remain live. Generated
  PHP stays in Linux. The dependency roots must be real directories.
- `mdev composer` runs in `/host` and refreshes both dependency copies on
  success. Start and Drush also check composer.json and composer.lock for changes.
  After switching branches, use `mdev composer install` to install the locked
  versions. Use `mdev sync` after applying patches on the Mac. Avoid writes
  to the guest copies, which are replaced on sync. Relative symlinks are
  preserved and external path repositories are outside the shared tree.
  Wait for sync to finish before using the site.
- `--https 8443` keeps HTTP and adds `https://PROJECT.localhost:8443`.
  The name comes from DDEV or the directory. Use a browser that resolves
  `*.localhost`. For curl, use `--resolve PROJECT.localhost:8443:127.0.0.1`.
  Install mkcert with `brew install mkcert` if needed. Trust setup is separate
  (`mkcert -install` changes trust stores). Only the project's leaf key and
  certificate directory is mounted read-only. It lives under
  `~/Library/Application Support/mdev/tls/`. Do not share private keys.
- Choose these options before the first start. Legacy configurations continue
  using the shared filesystem and HTTP. Use a separate checkout to try new
  options without changing a current site's container or database.

After the smoke test, `./tests/performance.py` checks Nginx, Drupal installation,
Composer, manual patches, live modules and TLS after restart on 18086 and 18443.
The test stops the project and retains its checkout, container and volumes.

## Prepare a Homebrew release locally

Run `./packaging/release.sh https://github.com/gareth-poole/mdev` with the intended
source repository URL. It takes the version from Cargo.toml, builds the arm64
archive, verifies its checksum, checks the binary signature and exercises
the extracted CLI. The archive, SHA256SUMS and Formula/mdev.rb are staged in
`target/homebrew/release/`. The formula expects a future release tag
`v<VERSION>`. The local installer uses a separate file URL.

Manual workflow runs only upload review artifacts. To publish, update the
version in Cargo.toml and Cargo.lock, push the tested commit to main and
push a matching lightweight tag (`v` followed by the exact Cargo version).
The tag must point at the tip of main. The workflow builds on Apple Silicon,
marks prerelease versions as such, publishes the archive and SHA256SUMS,
verifies the download, then commits the generated formula to main and tests
the tap. If main advances during the build the push can fail. In that case
verify the release checksum and apply the generated formula to main manually.
The binary is ad hoc signed without Developer ID notarization.

## First run

Install [Apple Container](https://github.com/apple/container/releases) and Rust
with Cargo. From this repository, run the full smoke test with an unused port:

```sh
./tests/smoke.sh 18080
```

This starts Apple Container, builds the CLI and image, creates a fresh Drupal
site under `target/`, imports a compressed test table, restarts the container,
checks the database and login page, then stops the site. It needs network access.
The printed directory and container remain available for inspection.

## Existing Drupal project

Build once from the mdev checkout (skip the build if you ran the smoke test):

```sh
container system start
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
```

From your Composer-managed Drupal project root:

```sh
mdev init 8080
mdev start
mdev composer install
mdev status
```

By default, `mdev init` creates a missing `settings.local.php` when
`<docroot>/sites/default/settings.php` includes it. For DDEV checkouts
that reference `settings.ddev.php` without a local include, it also appends
an mdev-only include to settings.php when possible. Review that Git diff.
Existing local settings are preserved. Keep the generated file out of Git.
Use `mdev init --no-settings` to skip both changes. For an already configured
project with a local include, run `mdev drupal-settings` to generate the file.

Startup checks the homepage over HTTPS when enabled, otherwise HTTP.
It reports redirects without following them and warns about Drupal installer
redirects and HTTP errors. These are advisory so a fresh site can still be
installed. For a failed or redirected Drupal homepage, mdev checks whether
the local MySQL or MariaDB database has tables.

### Copy a DDEV database

With the same project running in DDEV and mdev on different ports, run:

```sh
mdev migrate ddev
mdev drush cr
mdev drush status --fields=db-status,bootstrap
```

This copies DDEV's default database only. Use matching MariaDB or MySQL
engines. The command checks for an empty destination before export and again
before import. It skips DDEV hooks, checks the private temporary gzip export,
and removes it after the attempt. Keep other writers stopped during migration.
Failed imports can leave partial tables. Inspect them before retrying.
The command does not start or stop DDEV, copy uploads or change DDEV services.

For the default MariaDB setup, configure Drupal’s MySQL driver at `127.0.0.1:3306` inside
the guest. Database, username and password are all `db`. By default HTTP is
published on the Mac at <http://127.0.0.1:8080>. For a fresh database,
`mdev import-db /path/to/dump.sql.gz` streams SQL into db. Plain .sql works too.
Imports can overwrite tables and a failed import can leave partial changes.
Run `mdev drush cr` using project-local Drush, or `mdev shell` for Bash.

## Web server selection

Apache with mod_php is the default. To build an alternative from this checkout:

```sh
container build --target nginx -t mdev-drupal:nginx-v3 runtime
container build --target frankenphp -t mdev-drupal:frankenphp-v2 runtime
```

In a new project, use `mdev init 8080 nginx` for Nginx with PHP-FPM or
`mdev init 8080 frankenphp` for Caddy with FrankenPHP in classic mode.
Both are experimental Drupal front-controller configurations. They do not
interpret .htaccess rules. Use Drush for installation and database updates.

## Lifecycle and limitations

- `.mdev.yaml` requires `port: 8080` (or another port) and accepts an optional
  `server: apache`, `server: nginx` or `server: frankenphp` line. Optional keys are
  `name`, `performance` (true/false) and `https` (port). Choose before first start. Existing containers retain their original port and image.
- `mdev stop` keeps database files in the container's writable layer. Removing
  the container destroys that database. Back up before removal. Use `mdev status`
  to find the ID for `container logs ID` or `container delete ID` after stopping.
- IDs derive from the absolute project path using Rust's default hasher.
  Moving the checkout or changing Rust versions may change the ID.
- No HTTPS, automatic DNS, Craft support, or DDEV parity yet.

## Offline checks

```sh
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
```

These use a fake container executable to test command dispatch, arguments,
input streaming and lifecycle transitions. Only the smoke test runs Drupal.

## Compare with DDEV on OrbStack

After a successful smoke test, run `./tests/benchmark.py` from the repository
root in Terminal with Python 3, DDEV and OrbStack installed. Keep the Mac on
power and other workloads quiet. Leave port 18081 free. DDEV selects an available port on each start.

The script starts both engines and selects the OrbStack Docker endpoint for
its subprocesses. It copies the newest smoke site's code and dependencies into
two new projects under `target/mdevbench-*`, excluding the installed settings
and uploaded files. Each gets its own minimal Drupal install. PHP 8.4 and
MariaDB 11.8 are targeted on both sides. DDEV uses its usual web stack and
global performance mode. This measures the two workflows as configured,
including CLI overhead and different web servers.

Five rounds rotate execution order, with one test project active at a time.
The initial build, installation and warmup are excluded. Timings include:

- Project start through a verified login response with engines already running.
- A Drush cache rebuild followed by the first login request.
- Ten repeated and ten unique-query login requests per round. These use direct
  localhost HTTP without router or TLS. Unique URLs can still hit internal caches.
- Composer install with an existing vendor directory and unchanged lockfile.
- A compressed 50,000-row synthetic SQL import replacing just the test table,
  followed by a row count check outside the timed operation.

The table reports median milliseconds. A negative percentage means mdev took
less time. Raw samples are in `target/benchmark.json` after success and in
the run directory's `results.json` after each completed trial. The two projects
stop but retain their directories and databases. Both engines stay running.
This test excludes memory use, cold downloads, and real project workloads.
Run `python3 -B tests/test_benchmark.py` to test the harness without the engines.

### Compare PHP and MariaDB versions

After the smoke test, run `./tests/benchmark.py --stacks` with ports 18081
and 18082 free. Both sites use Nginx and mdev performance mode on Apple
Container. The script checks PHP and MariaDB through Drush before timing
8.4 with 11.8 against 8.5 with 12.3. It uses the same five rounds described
above and saves versions and samples in `target/stacks.json`. Composer timing
includes refreshing guest dependencies. The comparison measures both upgrades
together and cannot attribute a change to either one alone.

If the builder is offline and the original images are still installed, run
`./tests/benchmark.py --stacks --cached`. This requires `mdev-drupal:nginx`
and `mdev-drupal:nginx-v3-php8.5-mariadb12.3` locally and skips image builds.
The older baseline predates the larger FastCGI buffers and patch utility.
Treat these timings as a comparison of the two installed images.

### Four-way web server comparison

```sh
./tests/benchmark.py --servers
```

This builds all three image targets before timing. Use `--servers --skip-build`
to reuse existing images. Apache, Nginx and FrankenPHP use ports 18081,
18083 and 18084 respectively. DDEV uses a dynamic port. The raw report goes to
`target/servers.json`, leaving the two-way report untouched. The combined
cache rebuild and first HTTP time is calculated for each trial before taking
the median. FrankenPHP uses its upstream thread-safe PHP build and Composer
from the Composer image. Debian packages supply PHP and Composer on Apache
and Nginx. Treat the results as stack comparisons, especially for CLI tasks.

## Filesystem benchmark

Run `mdev build nginx` once, then `./tests/filesystem.py` after the smoke test.
The script reuses port 18085 sequentially. It creates independent sites from
the smoke project's code, verifies filesystem device IDs, warms PHP-FPM,
then runs five rebuild cycles per layout. Each cycle checks the login form and
times two directory scans including CLI overhead. Setup and copying are excluded.
The script removes its own benchmark containers and retains the fixture copies
and partial samples under `target/fsbench-*/`. The completed report is
`target/filesystem.json`. This tests a running development site, whereas the
server benchmark restarts the project on every trial.

| Report key | Files shared from the Mac |
| --- | --- |
| shared | Whole project |
| guest PHP | Whole project except Drupal's generated PHP storage |
| both shared | Only vendor and web/core |
| shared core | Only web/core |
| shared vendor | Only vendor |
| guest | None of the live site |

The last four layouts keep the remaining files on the guest disk and mount
any shared dependency directories read-only. They are benchmark fixtures.
Normal projects still share the entire checkout with the Mac.

## Licence

[MIT](LICENSE) © 2026 Gareth Poole.
