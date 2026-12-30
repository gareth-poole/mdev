set -euo pipefail
docroot=${MDEV_DOCROOT:-web}
# Only dev writes to the mirrors. Never follow dependency roots into the host.
for dir in vendor "$docroot/core"; do
  dest=/app/$dir
  [[ $(realpath "$dest") == "$dest" && $(stat -f -c %T "$dest") == ext2/ext3 ]]
  [[ $(stat -c %d "$dest") != $(stat -c %d /host) ]]
  [[ -d /host/$dir && ! -L /host/$dir ]]
  [[ $(stat -c %d "/host/$dir") == $(stat -c %d /host) ]] || { echo "Unexpected mount at /host/$dir" >&2; exit 1; }
done
stamp=/home/dev/.mdev-dependencies
current=$(cd /host && for file in composer.json composer.lock; do
    if [[ -f $file ]]; then sha256sum "$file"; fi
done)
if [[ $1 == auto && -f $stamp && $(cat "$stamp") == "$current" && -f /app/vendor/autoload.php && -f /app/$docroot/core/lib/Drupal.php ]]; then
  exit 0
fi
echo "Refreshing guest copies of vendor and $docroot/core…"
rm -f "$stamp"
# Stage both trees before changing either active copy. Preserve symlinks and
# executable bits without archiving the changing VirtioFS directory metadata.
declare -A staged
for dir in vendor "$docroot/core"; do
  staged[$dir]=$(mktemp -d "/app/$dir/.incoming.XXXXXXXX")
  cp -RP --preserve=mode,timestamps,links "/host/$dir/." "${staged[$dir]}/"
done
if [[ -f /host/vendor/autoload.php || -f /host/$docroot/core/lib/Drupal.php ]]; then
  test -f "${staged[vendor]}/autoload.php" && test -f "${staged[$docroot/core]}/lib/Drupal.php" || {
    echo 'Incomplete Drupal dependencies. Run mdev composer install.' >&2
    exit 1
  }
fi
for dir in vendor "$docroot/core"; do
  dest=/app/$dir
  staging=${staged[$dir]}
  find "$dest" -mindepth 1 -maxdepth 1 ! -path "$staging" ! -name lost+found -exec rm -rf -- {} +
  find "$staging" -mindepth 1 -maxdepth 1 -exec mv -t "$dest" -- {} +
  rmdir "$staging"
done
printf '%s' "$current" > "$stamp"
