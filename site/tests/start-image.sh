#!/bin/sh
# Starts an image of the site on 127.0.0.1:8080, with the only rights that it needs, and once more without any network.
set -eu

start() {
    docker run --detach --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges --user 65532 "$@"
}

start --name site --publish 127.0.0.1:8080:8080 "$1"
start --name site-alone --network none "$1"
curl --fail --silent --show-error --retry 10 --retry-all-errors --retry-delay 1 http://127.0.0.1:8080/healthz
# Still there after a few seconds: "docker wait" says nothing.
test -z "$(timeout 3 docker wait site-alone)"
