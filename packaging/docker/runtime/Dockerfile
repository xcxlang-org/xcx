FROM rust:1.93.1-bookworm@sha256:7c4ae649a84014c467d79319bbf17ce2632ae8b8be123ac2fb2ea5be46823f31 AS build

SHELL ["/bin/bash", "-o", "pipefail", "-c"]

RUN apt-get update \
    && apt-get install -y --no-install-recommends mold \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY .cargo/config.toml .cargo/config.toml
COPY src/ src/
COPY lib/VERSION lib/VERSION
COPY lib/mathlib/ lib/mathlib/
COPY lib/pax/src/ lib/pax/src/
COPY lib/explainer/ lib/explainer/
COPY packaging/windows/resources/LICENSE.txt LICENSE.txt

ARG XCX_VERSION
ARG SOURCE_REVISION
RUN test -n "$XCX_VERSION" \
    && test "$(tr -d '[:space:]' < lib/VERSION)" = "$XCX_VERSION" \
    && cargo build --release --locked

RUN install -d /out/bin /out/lib /out/share/xcx \
    && install -m 0755 target/release/xcx /out/bin/xcx \
    && cp -R lib/. /out/lib/ \
    && chmod -R a=rX /out/lib \
    && install -m 0644 LICENSE.txt /out/share/xcx/LICENSE.txt \
    && install -m 0644 Cargo.lock /out/share/xcx/Cargo.lock \
    && find Cargo.toml Cargo.lock .cargo src lib LICENSE.txt -type f -print0 \
       | sort -z | xargs -0 sha256sum > /out/share/xcx/source.sha256 \
    && rustc --version > /out/share/xcx/build-info.txt \
    && cargo --version >> /out/share/xcx/build-info.txt \
    && printf 'xcx_version=%s\nsource_revision=%s\n' "$XCX_VERSION" "$SOURCE_REVISION" \
       >> /out/share/xcx/build-info.txt \
    && cd /out \
    && find bin lib -type f -print0 | sort -z | xargs -0 sha256sum \
       > share/xcx/runtime.sha256

FROM debian:bookworm-slim@sha256:99c0b25c46d0214d5a2091092e7908907dcaecd6a962cde0ac700acee222b6f3

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
       ca-certificates libgcc-s1 tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 xcx \
    && useradd --uid 10001 --gid 10001 --no-create-home \
       --home-dir /nonexistent --shell /usr/sbin/nologin xcx \
    && install -d -m 0755 /app \
    && install -d -m 0750 -o 10001 -g 10001 /app/data

COPY --from=build /out/ /opt/xcx/

ARG XCX_VERSION
ARG SOURCE_REVISION
LABEL org.opencontainers.image.title="XCX runtime" \
      org.opencontainers.image.version="$XCX_VERSION" \
      org.opencontainers.image.revision="$SOURCE_REVISION" \
      org.opencontainers.image.source="https://github.com/xcxlang-org/xcx" \
      org.opencontainers.image.licenses="Apache-2.0"

RUN test "$(/opt/xcx/bin/xcx --version)" = "xcx ${XCX_VERSION} (linux/$(uname -m))" \
    && dpkg-query -W -f='${Package}\t${Version}\n' \
       > /opt/xcx/share/xcx/packages.tsv

ENV PATH="/opt/xcx/bin:${PATH}"
WORKDIR /app
USER 10001:10001
STOPSIGNAL SIGTERM
ENTRYPOINT ["/opt/xcx/bin/xcx"]
CMD ["--help"]
