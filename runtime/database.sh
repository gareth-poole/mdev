# Sourced by mdev-boot. Leave the selected database process in $db.
case "$MDEV_DB" in
  mariadb|mysql)
    install -d -o mysql -g mysql /run/mysqld
    socket=/run/mysqld/mysqld.sock
    if [[ $MDEV_DB == mysql ]]; then
      if [[ ! -d /var/lib/mysql/mysql ]]; then
        mysqld --no-defaults --basedir=/usr --plugin-dir=/usr/lib64/mysql/plugin --initialize-insecure --user=mysql --datadir=/var/lib/mysql
      fi
      # Bootstrap over a private socket before accepting TCP clients.
      if [[ ! -e /root/.mdev-mysql.cnf ]]; then
        install -d -m 0700 -o mysql -g mysql /run/mysqld/private
        mysqld --no-defaults --basedir=/usr --plugin-dir=/usr/lib64/mysql/plugin --user=mysql --mysqlx=OFF --skip-networking --datadir=/var/lib/mysql --socket=/run/mysqld/private/init.sock &
        initpid=$!
        for attempt in {1..60}; do
          kill -0 "$initpid"
          if mysql -uroot --socket=/run/mysqld/private/init.sock -e 'SELECT 1' >/dev/null 2>&1; then break; fi
          sleep 1
        done
        password=$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')
        (umask 077; printf '[client]\npassword=%s\n' "$password" > /root/.mdev-mysql.tmp)
        mysql -uroot --socket=/run/mysqld/private/init.sock <<SQL
ALTER USER 'root'@'localhost' IDENTIFIED BY '$password';
SQL
        mv /root/.mdev-mysql.tmp /root/.mdev-mysql.cnf
        unset password
        kill -TERM "$initpid"
        wait "$initpid"
      fi
      mysqld --no-defaults --basedir=/usr --plugin-dir=/usr/lib64/mysql/plugin --user=mysql --bind-address=127.0.0.1 --mysqlx=OFF --datadir=/var/lib/mysql --socket="$socket" &
    else
      mariadbd --user=mysql --bind-address=127.0.0.1 --socket="$socket" &
    fi
    db=$!
    client=("$MDEV_DB" --socket="$socket" -uroot)
    if [[ $MDEV_DB == mysql ]]; then client=(mysql --defaults-extra-file=/root/.mdev-mysql.cnf --socket="$socket" -uroot); fi
    for attempt in {1..60}; do
      kill -0 "$db"
      if "${client[@]}" -e 'SELECT 1' >/dev/null 2>&1; then break; fi
      sleep 1
    done
    "${client[@]}" <<'SQL'
CREATE DATABASE IF NOT EXISTS db CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
CREATE USER IF NOT EXISTS 'db'@'127.0.0.1' IDENTIFIED BY 'db';
GRANT ALL ON db.* TO 'db'@'127.0.0.1';
SQL
    ;;
  postgres)
    install -d -o postgres -g postgres /run/postgresql
    setpriv --reuid=postgres --regid=postgres --init-groups "/usr/lib/postgresql/$MDEV_DB_VERSION/bin/postgres" \
       -D "/var/lib/postgresql/$MDEV_DB_VERSION/main" -c "config_file=/etc/postgresql/$MDEV_DB_VERSION/main/postgresql.conf" -h 127.0.0.1 &
    db=$!
    for attempt in {1..60}; do
      kill -0 "$db"
      if pg_isready -q -U postgres; then break; fi
      sleep 1
    done
    runuser -u postgres -- psql -X -v ON_ERROR_STOP=1 <<'SQL'
SELECT 'CREATE ROLE db LOGIN PASSWORD ''db''' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname='db') \gexec
SELECT 'CREATE DATABASE db OWNER db' WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname='db') \gexec
\connect db
CREATE EXTENSION IF NOT EXISTS pg_trgm;
SQL
    ;;
  sqlite)
    runuser -u dev -- sqlite3 /home/dev/db.sqlite 'PRAGMA user_version;' >/dev/null
    ;;
esac
