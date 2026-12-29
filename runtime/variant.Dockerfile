# Rendered from validated values only. The existing 8.4/MariaDB 11.8
# images keep their original Dockerfile and cache keys.
@MYSQL_STAGE@
FROM @BASE@ AS selected
USER root
ENV MDEV_SERVER=@SERVER@ MDEV_PHP=@PHP@ MDEV_DB=@ENGINE@ MDEV_DB_VERSION=@VERSION@ MDEV_STACK=@STACK@
COPY --from=composer:2 /usr/bin/composer /usr/local/bin/composer
@MYSQL_COPY@
COPY install.sh /tmp/install.sh
COPY nginx.conf /tmp/nginx.conf
COPY Caddyfile /etc/caddy/Caddyfile
RUN bash /tmp/install.sh && rm /tmp/install.sh /tmp/nginx.conf
COPY boot.sh /usr/local/bin/mdev-boot
COPY database.sh /usr/local/bin/mdev-database
WORKDIR /app
ENTRYPOINT []
CMD ["/bin/bash", "/usr/local/bin/mdev-boot"]
