#!/bin/bash
# Run from the repository root. Leaves a dedicated site for inspection.
set -euo pipefail
port=${1:-18080}
command -v container >/dev/null || { echo 'Install Apple Container first.' >&2; exit 1; }
container system start
cargo build --release --locked
export PATH="$PWD/target/release:$PATH"
container build -t mdev-drupal:apache-v2 runtime
site=$(mktemp -d "$PWD/target/drupal.XXXXXXXX")
echo "Test site: $site"
cd "$site"
mdev init "$port"
mdev start
trap 'mdev stop' EXIT
mdev composer create-project --no-interaction 'drupal/recommended-project:^11' scaffold
# Composer requires an empty destination. Move the scaffold including dotfiles.
shopt -s dotglob
mv scaffold/* .
rmdir scaffold
mdev composer require --no-interaction 'drush/drush:^13'
mdev drush site:install minimal --db-url=mysql://db:db@127.0.0.1/db -y
mdev drush cr
printf 'CREATE TABLE mdev_check (id INT);\n' | gzip > check.sql.gz
mdev import-db check.sql.gz
mdev stop
trap - EXIT
mdev start
trap 'mdev stop' EXIT
mdev drush sql:query 'SELECT COUNT(*) FROM mdev_check'
curl --fail --silent --show-error --location --max-time 30 "http://127.0.0.1:$port/user/login" > login.html
grep -q 'user-login-form' login.html
echo 'Drupal login page and database restart check passed.'
mdev stop
trap - EXIT
printf 'Site stopped. Restart this installation with:\n  cd %q && ../release/mdev start\n' "$site"
printf 'Then open http://127.0.0.1:%s/user/login\n' "$port"
