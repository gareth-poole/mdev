# The read-only mount contains one leaf certificate and its key, never the CA.
set -eu
case "$MDEV_SERVER" in
  nginx)
    file=/etc/nginx/sites-available/default
    if ! grep -q 'listen 8443' "$file"; then
      sed -i '/listen 80 default_server;/a\    listen 8443 ssl;\n    ssl_certificate /mdev-tls/site.pem;\n    ssl_certificate_key /mdev-tls/key.pem;' "$file"
    fi
    nginx -t
    ;;
  apache)
    a2enmod ssl
    cat > /etc/apache2/sites-enabled/mdev-https.conf <<CONF
Listen 8443
<VirtualHost *:8443>
  DocumentRoot /app/${MDEV_DOCROOT:-web}
  SSLEngine on
  SSLCertificateFile /mdev-tls/site.pem
  SSLCertificateKeyFile /mdev-tls/key.pem
</VirtualHost>
CONF
    apache2ctl configtest
    ;;
  frankenphp)
    file=/etc/caddy/Caddyfile
    if ! grep -q ':8443' "$file"; then
      sed -n '/^:8080 {/,$p' "$file" | sed '1c\:8443 {\n    tls /mdev-tls/site.pem /mdev-tls/key.pem' > /tmp/mdev-tls.conf
      cat /tmp/mdev-tls.conf >> "$file"
    fi
    ;;
  *) exit 1 ;;
esac
exec /bin/bash /usr/local/bin/mdev-boot
