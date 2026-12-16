# syntax=docker/dockerfile:1.7

ARG NODE_VERSION=22
ARG RUST_VERSION=1.100
ARG XX_VERSION=1.6.1

FROM --platform=$BUILDPLATFORM node:${NODE_VERSION}-alpine AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci --no-fund --no-audit
COPY web/ ./
RUN npm run build

FROM --platform=$BUILDPLATFORM tonistiigi/xx:${XX_VERSION} AS xx

FROM --platform=$BUILDPLATFORM rust:${RUST_VERSION}-alpine AS build
COPY --from=xx / /
RUN apk add --no-cache clang lld musl-dev file
ARG TARGETPLATFORM
# SQLite compile du C pour la cible.
RUN xx-apk add --no-cache musl-dev gcc
WORKDIR /src
COPY Cargo.toml Cargo.lock rustfmt.toml ./
COPY crates ./crates
COPY catalog ./catalog
COPY --from=web /web/dist ./web/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=horizon-target-${TARGETPLATFORM} \
    xx-cargo build --release --locked -p horizon-server \
 && xx-verify --static "target/$(xx-cargo --print-target-triple)/release/horizon" \
 && cp "target/$(xx-cargo --print-target-triple)/release/horizon" /horizon \
 && mkdir -p /rootfs/data

FROM scratch
LABEL org.opencontainers.image.title="Horizon" \
      org.opencontainers.image.description="Tableau de bord auto-hébergé : vos apps et raccourcis, simplement."
COPY --from=build /horizon /usr/local/bin/horizon
COPY catalog/icons/LICENSE catalog/icons/NOTICE.md /licenses/dashboard-icons/
# Pas d'instruction VOLUME : un volume anonyme masquerait l'avertissement « /data n'est pas un volume » et serait
# perdu à la mise à jour. Un volume nommé hérite des droits 99:100 de ce dossier.
COPY --from=build --chown=99:100 /rootfs/ /
ENV HORIZON_DATA_DIR=/data \
    HORIZON_PORT=7480 \
    HORIZON_LOG=info
USER 99:100
EXPOSE 7480/tcp
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/horizon", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/horizon"]
