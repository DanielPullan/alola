# Pico 2.1.4 as its Composer starter sets it up. All versions are fixed.
ARG PHP_IMAGE=php:7.4.33-cli-bullseye@sha256:620a6b9f4d4feef2210026172570465e9d0c1de79766418d3affd09190a7fda5

# Composer 2.2 is the line that is kept for old packages. Later ones refuse
# versions with known faults, and Twig 1 and Pico's parser have some.
FROM composer:2.2.34@sha256:de33f26149107ccc91de53c80425c08431a496bee82c8113a1a53c098e0d6194 AS build
ARG PICO_DEPRECATED=0
ENV COMPOSER_ALLOW_SUPERUSER=1 COMPOSER_NO_INTERACTION=1
WORKDIR /pico
RUN set -eu; \
    composer create-project --no-install --no-scripts picocms/pico-composer . v2.1; \
    composer config platform.php 7.4.33; \
    composer config --no-plugins allow-plugins.picocms/composer-installer true; \
    composer remove --no-update picocms/pico-deprecated; \
    composer require --no-update \
        picocms/pico:2.1.4 picocms/pico-theme:2.1.4 picocms/composer-installer:1.0.1 \
        twig/twig:1.44.8 symfony/yaml:2.8.52 symfony/polyfill-ctype:1.31.0; \
    if [ "$PICO_DEPRECATED" = 1 ]; then \
        composer require --no-update picocms/pico-deprecated:2.1.4; \
    fi; \
    composer install --no-dev --no-scripts --prefer-dist --optimize-autoloader
# A version could be made to mean something else. These are the commits.
RUN set -eu; for commit in \
        7228129cade3f812f22904b503c939b04a75c9dd \
        fe7a50eceb4a3c867cc9fa9c0aa906b1067d1955 \
        e756b1bf8642ab1091403e902b0503f1cec7527d \
        02c1859112aa779d9ab394ae4f3381911d84052b; \
    do grep -q "$commit" composer.lock; done; \
    mkdir empty

FROM ${PHP_IMAGE}
COPY --from=build /pico /pico
COPY php.ini /usr/local/etc/php/conf.d/corpus.ini
COPY router.php /pico/router.php
USER 65534:65534
WORKDIR /pico
CMD ["php", "-S", "0.0.0.0:8080", "-t", "/pico/empty", "/pico/router.php"]
