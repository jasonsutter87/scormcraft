# Moodle as a school would run it, for trying SCORMCraft's exports in it
# (docs/development.md). Only ever on this machine.
FROM moodlehq/moodle-php-apache:8.4
ARG MOODLE=v5.3.2
RUN mkdir -p /var/www/moodle \
 && curl -fsSL "https://github.com/moodle/moodle/archive/refs/tags/$MOODLE.tar.gz" | tar xz -C /var/www/moodle --strip-components=1
WORKDIR /var/www/moodle
RUN curl -fsSL https://getcomposer.org/download/2.8.12/composer.phar -o /usr/local/bin/composer \
 && COMPOSER_ALLOW_SUPERUSER=1 php /usr/local/bin/composer install --no-dev --classmap-authoritative --no-interaction --no-progress
COPY config.php ./
COPY add.php results.php admin/cli/
ENV APACHE_DOCUMENT_ROOT=/var/www/moodle/public
