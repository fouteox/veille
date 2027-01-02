# From the root of the repository: docker build --file site/Dockerfile .
# Everything here has a fixed version, so that only a merge changes the site. Dependabot proposes the next ones.
FROM node:26-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS node

FROM node AS demo
WORKDIR /src/dashboard
COPY dashboard/package.json dashboard/package-lock.json dashboard/.npmrc ./
RUN npm ci --ignore-scripts
COPY protocol ../protocol
COPY dashboard ./
RUN npm run build:demo

FROM node AS site
WORKDIR /src/site
COPY site/package.json site/package-lock.json site/.npmrc ./
RUN npm ci --ignore-scripts
COPY docs ../docs
COPY dashboard/static/favicon.svg ../dashboard/static/
COPY site ./
RUN npm run build

FROM caddy:2.11.9-alpine@sha256:003a97808e781aa9f7e75cc2f43d34d461099031faf5e20faefb9f61126836f0 AS server
# The copy loses the right to open the ports under 1024: a container without any right could not start it.
RUN cp /usr/bin/caddy /caddy

FROM scratch
COPY --from=server /caddy /caddy
# The licenses ask to come with what they cover. Those of the demo are in its folder.
COPY --from=site /usr/share/common-licenses/Apache-2.0 /usr/share/licenses/caddy/LICENSE
COPY --from=site /src/site/node_modules/@astrojs/starlight/LICENSE /usr/share/licenses/starlight/LICENSE
COPY --from=site /src/site/node_modules/expressive-code/LICENSE /usr/share/licenses/expressive-code/LICENSE
COPY --from=site /src/site/node_modules/pagefind/LICENSE/LICENSE /usr/share/licenses/pagefind/LICENSE
COPY site/Caddyfile /Caddyfile
COPY --from=site /src/site/dist /srv
COPY --from=demo /src/dashboard/build-demo /srv/demo
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/caddy", "run", "--config", "/Caddyfile"]
