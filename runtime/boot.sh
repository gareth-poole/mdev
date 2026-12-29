#!/bin/bash
set -eu
# Match the owner of the project mount without changing host permissions.
owner=$(stat -c %u /app)
if (( owner != 0 && owner != $(id -u dev) )); then usermod -u "$owner" dev; fi
children=()
db=''
shutdown() {
  if [[ $MDEV_SERVER == apache ]]; then apache2ctl -k graceful-stop || true; fi
  for pid in "${children[@]}"; do kill -TERM "$pid" 2>/dev/null || true; done
  if [[ -n $db ]]; then
    kill -TERM "$db" 2>/dev/null || true
    wait "$db" || true
  fi
}
trap shutdown EXIT
trap 'exit 0' TERM INT
if [[ -f /usr/local/bin/mdev-database ]]; then
  source /usr/local/bin/mdev-database
else
  install -d -o mysql -g mysql /run/mysqld
  mariadbd --user=mysql --bind-address=127.0.0.1 &
  db=$!
for attempt in {1..60}; do
  kill -0 "$db"
  if mariadb-admin ping --silent; then break; fi
  sleep 1
done
mariadb <<'SQL'
CREATE DATABASE IF NOT EXISTS db CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
CREATE USER IF NOT EXISTS 'db'@'127.0.0.1' IDENTIFIED BY 'db';
GRANT ALL ON db.* TO 'db'@'127.0.0.1';
SQL
fi
case "$MDEV_SERVER" in
  apache)
    sed -i "s/APACHE_RUN_USER=www-data/APACHE_RUN_USER=dev/" /etc/apache2/envvars
    apache2ctl -D FOREGROUND &
    ;;
  nginx)
    mkdir -p /run/php
    php_version=${MDEV_PHP:-8.4}
    "php-fpm$php_version" -F &
    children+=("$!")
    for attempt in {1..100}; do
      [[ -S /run/php/php${php_version}-fpm.sock ]] && break
      sleep 0.05
    done
    test -S /run/php/php${php_version}-fpm.sock
    nginx -g 'daemon off;' &
    ;;
  frankenphp)
    export HOME=/home/dev XDG_CONFIG_HOME=/home/dev/.config XDG_DATA_HOME=/home/dev/.local/share
    setpriv --reuid=dev --regid=dev --init-groups frankenphp run --config /etc/caddy/Caddyfile --adapter caddyfile &
    ;;
  *) exit 1 ;;
esac
children+=("$!")
wait -n
