# Executed as root only to initialise the three guest volumes. Never change
# ownership or remove files until all destinations are verified as guest mounts.
set -eu
docroot=${MDEV_DOCROOT:-web}
for dir in vendor "$docroot/core" "$docroot/sites/default/files/php"; do
  dest=/app/$dir
  [[ ! -L $dest && $(realpath "$dest") == "$dest" ]]
  [[ $(stat -f -c %T "$dest") == ext2/ext3 ]]
  [[ $(stat -c %d "$dest") != $(stat -c %d /app) ]]
  [[ $(stat -c %d "$dest") != $(stat -c %d /host) ]]
done
uid=$(stat -c %u /host)
if [[ $uid != 0 && $uid != $(id -u dev) ]]; then usermod -u "$uid" dev; fi
chown dev:dev /app/vendor "/app/$docroot/core" "/app/$docroot/sites/default/files/php"
