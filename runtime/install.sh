#!/bin/bash
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update
apt-get -o Acquire::Retries=3 install -y --no-install-recommends ca-certificates curl gnupg git patch unzip util-linux
. /etc/os-release
sources=/etc/apt/sources.list.d
keys=/usr/share/keyrings
if [[ $MDEV_PHP != 8.4 || $VERSION_CODENAME != trixie ]] && [[ $MDEV_SERVER != frankenphp ]]; then
  curl -fsSL https://packages.sury.org/debsuryorg-archive-keyring.deb -o /tmp/php-keyring.deb
  dpkg -i /tmp/php-keyring.deb
  echo "deb [signed-by=$keys/debsuryorg-archive-keyring.gpg] https://packages.sury.org/php/ $VERSION_CODENAME main" > "$sources/php.list"
fi
case "$MDEV_DB" in
  mariadb)
    case "$MDEV_DB_VERSION" in
      10.11|11.8) ;; # Debian bookworm and trixie respectively.
      11.4|12.3)
        curl -fsSL https://mariadb.org/mariadb_release_signing_key.pgp | gpg --dearmor > "$keys/mdev-maria.gpg"
        echo "deb [signed-by=$keys/mdev-maria.gpg] https://deb.mariadb.org/$MDEV_DB_VERSION/debian $VERSION_CODENAME main" > "$sources/mdev-maria.list"
        printf 'Package: *\nPin: release o=MariaDB\nPin-Priority: 1001\n' > /etc/apt/preferences.d/mdev-maria
        ;;
    esac
    db_packages=(mariadb-server mariadb-client)
    driver=mysql
    ;;
  mysql)
    db_packages=()
    driver=mysql
    groupadd --system mysql
    useradd --system -g mysql -d /var/lib/mysql mysql
    install -d -o mysql -g mysql /var/lib/mysql
    ;;
  postgres)
    curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc -o "$keys/mdev-pg.asc"
    echo "deb [signed-by=$keys/mdev-pg.asc] https://apt.postgresql.org/pub/repos/apt $VERSION_CODENAME-pgdg main" > "$sources/mdev-pg.list"
    db_packages=("postgresql-$MDEV_DB_VERSION" "postgresql-client-$MDEV_DB_VERSION")
    driver=pgsql
    ;;
  sqlite)
    db_packages=(sqlite3)
    driver=sqlite3
    ;;
esac
apt-get -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update
if (( ${#db_packages[@]} )); then
  apt-get -o Acquire::Retries=3 install -y --no-install-recommends "${db_packages[@]}"
fi
useradd -m dev
usermod -aG www-data dev
php="php$MDEV_PHP"
if [[ $MDEV_SERVER == frankenphp ]]; then
  extensions=(gd intl zip)
  if [[ $driver == mysql ]]; then extensions+=(pdo_mysql); fi
  if [[ $driver == pgsql ]]; then extensions+=(pdo_pgsql pgsql); fi
  if [[ $MDEV_PHP != 8.5 ]]; then extensions+=(opcache); fi
  install-php-extensions "${extensions[@]}"
  echo 'memory_limit=512M' > /usr/local/etc/php/conf.d/99-mdev.ini
else
  packages=("$php"-{cli,curl,gd,intl,mbstring,xml,zip} "$php-$driver")
  if [[ $MDEV_SERVER == nginx ]]; then
    packages+=(nginx "$php-fpm")
  else
    packages+=(apache2 "libapache2-mod-$php")
  fi
  apt-get -o Acquire::Retries=3 install -y --no-install-recommends "${packages[@]}"
  if [[ $MDEV_SERVER == nginx ]]; then
    sed -i 's/^user = www-data/user = dev/' "/etc/php/$MDEV_PHP/fpm/pool.d/www.conf"
    echo 'memory_limit=512M' > "/etc/php/$MDEV_PHP/fpm/conf.d/99-mdev.ini"
    sed "s/php8.4-fpm.sock/$php-fpm.sock/" /tmp/nginx.conf > /etc/nginx/sites-available/default
    nginx -t
    "php-fpm$MDEV_PHP" -t
  else
    a2enmod rewrite headers
    sed -i 's|DocumentRoot /var/www/html|DocumentRoot /app/web|' /etc/apache2/sites-available/000-default.conf
    printf '<Directory /app/web>\nAllowOverride All\nOptions FollowSymLinks\nRequire all granted\n</Directory>\n' >> /etc/apache2/apache2.conf
    echo 'memory_limit=512M' > "/etc/php/$MDEV_PHP/apache2/conf.d/99-mdev.ini"
    apache2ctl configtest
  fi
fi
[[ $(php -r 'echo PHP_MAJOR_VERSION.".".PHP_MINOR_VERSION;') == "$MDEV_PHP" ]]
php -r 'exit(extension_loaded("pdo_".$argv[1]) ? 0 : 1);' "${driver%3}"
case "$MDEV_DB" in
  mariadb) mariadbd --version | grep -F "$MDEV_DB_VERSION." ;;
  mysql) mysqld --version | grep -F "$MDEV_DB_VERSION."; mysql --version; mysqldump --version ;;
  postgres) "/usr/lib/postgresql/$MDEV_DB_VERSION/bin/postgres" --version | grep -F "$MDEV_DB_VERSION." ;;
  sqlite) sqlite3 --version | grep '^3\.' ;;
esac
rm -rf /var/lib/apt/lists/*
