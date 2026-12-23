# syntax=docker/dockerfile:1

# From the root of the repository: docker build --file site/Dockerfile .
FROM --platform=$BUILDPLATFORM node:26-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS site
WORKDIR /src/site
COPY site/package.json site/package-lock.json site/.npmrc ./
RUN npm ci --ignore-scripts
COPY docs ../docs
COPY dashboard/static/favicon.svg ../dashboard/static/
COPY site ./
RUN npm run build

# Without a digest: the image is built again each week, to receive the fixes of Caddy.
FROM caddy:2-alpine AS caddy

FROM --platform=$BUILDPLATFORM caddy:2-alpine AS server
COPY --from=caddy /usr/bin/caddy /tmp/
# The copy loses the right to open the ports under 1024: a container without any right could not start it.
RUN cp /tmp/caddy /caddy

FROM scratch
COPY --from=server /caddy /caddy
COPY site/Caddyfile /Caddyfile
COPY --from=site /src/site/dist /srv
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/caddy", "run", "--config", "/Caddyfile"]
