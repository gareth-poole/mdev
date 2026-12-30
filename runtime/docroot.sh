# Only rewrite server files inside this container. Keep restarts idempotent.
set -eu
set_docroot() {
  sed -Ei "s#/app/web([;>[:space:]]|$)#/app/$MDEV_DOCROOT\\1#g" "$1"
  grep -Fq "/app/$MDEV_DOCROOT" "$1"
}
case "${MDEV_SERVER:-apache}" in
  nginx) set_docroot /etc/nginx/sites-available/default ;;
  apache)
    set_docroot /etc/apache2/sites-available/000-default.conf
    set_docroot /etc/apache2/apache2.conf
    ;;
  frankenphp) set_docroot /etc/caddy/Caddyfile ;;
  *) exit 1 ;;
esac
