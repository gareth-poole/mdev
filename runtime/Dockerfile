FROM dunglas/frankenphp:1-php8.4-trixie AS frankenphp
USER root
RUN install-php-extensions gd intl pdo_mysql zip opcache \
    && apt-get -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update && DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 install -y --no-install-recommends \
       mariadb-server mariadb-client git patch unzip ca-certificates util-linux \
    && patch --version \
    && rm -rf /var/lib/apt/lists/* \
    && echo 'memory_limit=512M' > /usr/local/etc/php/conf.d/99-mdev.ini \
    && useradd -m dev && usermod -aG www-data dev
COPY --from=composer:2 /usr/bin/composer /usr/local/bin/composer
COPY Caddyfile /etc/caddy/Caddyfile
COPY boot.sh /usr/local/bin/mdev-boot
ENV MDEV_SERVER=frankenphp
WORKDIR /app
ENTRYPOINT []
CMD ["/bin/bash", "/usr/local/bin/mdev-boot"]

FROM debian:trixie-slim AS base
RUN apt-get -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update && DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 install -y --no-install-recommends \
    mariadb-server mariadb-client composer git patch unzip ca-certificates \
    php-cli php-curl php-gd php-intl php-mbstring php-mysql php-xml php-zip \
    && patch --version \
    && rm -rf /var/lib/apt/lists/* \
    && useradd -m dev && usermod -aG www-data dev
COPY boot.sh /usr/local/bin/mdev-boot
WORKDIR /app
CMD ["/bin/bash", "/usr/local/bin/mdev-boot"]

FROM base AS nginx
ENV MDEV_SERVER=nginx
RUN apt-get -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update && DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 install -y --no-install-recommends nginx php8.4-fpm \
    && rm -rf /var/lib/apt/lists/* \
    && sed -i 's/^user = www-data/user = dev/' /etc/php/8.4/fpm/pool.d/www.conf \
    && echo 'memory_limit=512M' > /etc/php/8.4/fpm/conf.d/99-mdev.ini
COPY nginx.conf /etc/nginx/sites-available/default
RUN nginx -t && php-fpm8.4 -t

FROM base AS apache
ENV MDEV_SERVER=apache
RUN apt-get -o Acquire::Retries=3 -o APT::Update::Error-Mode=any update && DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::Retries=3 install -y --no-install-recommends apache2 libapache2-mod-php \
    && rm -rf /var/lib/apt/lists/* \
    && a2enmod rewrite headers \
    && sed -i 's|DocumentRoot /var/www/html|DocumentRoot /app/web|' /etc/apache2/sites-available/000-default.conf \
    && printf '<Directory /app/web>\nAllowOverride All\nOptions FollowSymLinks\nRequire all granted\n</Directory>\n' >> /etc/apache2/apache2.conf \
    && echo 'memory_limit=512M' > /etc/php/8.4/apache2/conf.d/99-mdev.ini
