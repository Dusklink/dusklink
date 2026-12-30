#!/bin/sh
set -eu

domain=${DUSKLINK_DOMAIN:?missing domain}

# Caddy may switch issuers. Select the newest complete pair for this host.
latest_cert() {
    newest=
    for cert in /certs/*/"$domain/$domain.crt"; do
        key=${cert%.crt}.key
        [ -s "$cert" ] && [ -r "$cert" ] && [ -s "$key" ] && [ -r "$key" ] || continue
        if [ -z "$newest" ] || [ "$cert" -nt "$newest" ]; then
            newest=$cert
        fi
    done
    [ -n "$newest" ] || return 1
    printf '%s\n' "$newest"
}

echo "Waiting for Caddy's certificate for $domain"
until cert=$(latest_cert); do
    sleep 3
done
original=$(sha256sum "$cert")

# 1.0.5 reads TLS files only at startup. After exec, $$ is the server PID.
# Docker's init forwards signals and unless-stopped restarts the container.
(
    while sleep 60; do
        current=$(latest_cert) || continue
        fingerprint=$(sha256sum "$current") || continue
        if [ "$fingerprint" != "$original" ]; then
            echo "Caddy renewed the certificate for $domain, restarting Dusklink"
            kill -TERM "$$"
            exit 0
        fi
    done
) &

exec "$@" --web-origin "https://$domain" --tls-cert "$cert" --tls-key "${cert%.crt}.key"
