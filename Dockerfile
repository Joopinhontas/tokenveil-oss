# Bases are pinned by digest. To update one: docker pull, then
# docker inspect -f '{{index .RepoDigests 0}}' <image>.

FROM rust:1.100-slim-trixie@sha256:996ea1f6b13cbc7c6af06cca5e109a178aadc9717bfcd58ca64240f9bbc15e7c AS rust
WORKDIR /src
# The runtime of the detection models is C++.
RUN apt-get update && apt-get install -y --no-install-recommends g++
# cargo-auditable records the crate list in the binary, so that image scanners
# and the bill of materials see it.
COPY .cargo .cargo
RUN cargo install --locked cargo-auditable@0.7.8
COPY . .

FROM rust AS check
# The tests run the script that connects a workstation, which needs curl.
RUN apt-get install -y --no-install-recommends curl
RUN rustup component add clippy rustfmt && cargo install --locked cargo-deny@0.22.3
RUN cargo fmt --check \
    && cargo clippy --workspace --all-targets --locked -- -D warnings \
    && cargo test --workspace --locked \
    && cargo deny check \
    && tools/ci/program-dependencies.sh

# The web application: static files, embedded in the binary. Node is only used
# here. VITE_DEMO=1 adds the labelled demonstration (#/demo); a normal image
# does not contain it.
FROM node:24-trixie-slim@sha256:dba4ec110a0d6a2f5c030319586a231e634325e344b80577e25f9cbf303aa6f7 AS node
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./

FROM node AS check-web
RUN npm run check && npm run lint && npm test

FROM node AS build-web
ARG VITE_DEMO=""
RUN VITE_DEMO="$VITE_DEMO" npm run build && npm run size
FROM scratch AS web
COPY --from=build-web /web/dist /

FROM rust AS build
COPY --from=web / /web/
ENV TOKENVEIL_WEB_DIST=/web
RUN cargo auditable build --release --locked -p tokenveil

# About 460 MB, checked against crates/tv-engine/models.json, or 115 MB with
# --build-arg DETECTION=light, for a server that sets TOKENVEIL_DETECTION=light.
# On a network that cannot reach the source:
# --build-context models=<directory filled elsewhere>.
FROM rust AS download
ARG DETECTION=default
RUN apt-get update && apt-get install -y --no-install-recommends curl jq
RUN bash tools/models/fetch.sh /models "$DETECTION"
FROM scratch AS models
COPY --from=download /models /

# The Python that the browsers run: 13 MB, checked against
# crates/tv-server/python.json. The same option works: --build-context python=...
FROM rust AS download-python
RUN apt-get update && apt-get install -y --no-install-recommends curl jq
RUN bash tools/python/fetch.sh /python
FROM scratch AS python
COPY --from=download-python /python /

# Licence texts of what the program contains: the Rust dependencies (about.toml,
# about.hbs), the npm packages and fonts of the web application, ONNX Runtime and
# its own dependencies. Also shipped next to the binaries of a release: see the
# `binary` stage below.
FROM node AS web-licenses
COPY tools/licenses/web.mjs /licenses/
RUN node /licenses/web.mjs > /web.txt

FROM rust AS licenses
RUN cargo install --locked --features cli cargo-about@0.9.3 \
    && cargo about generate about.hbs --locked --output-file /rust.txt
# The version that ort-sys links. When it changes, so do these two files.
RUN grep -rqF "ms@1.31.0/" "$CARGO_HOME"/registry/src/*/ort-sys-*/build
ADD --checksum=sha256:2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c \
    https://raw.githubusercontent.com/microsoft/onnxruntime/v1.31.0/LICENSE /onnx/1.txt
ADD --checksum=sha256:143764b952fdb1a7c69ce653bfba74a7744d6a8a573bfb73e235fba356c83de3 \
    https://raw.githubusercontent.com/microsoft/onnxruntime/v1.31.0/ThirdPartyNotices.txt /onnx/2.txt
# The version of crates/tv-server/python.json. When it changes, so do these two.
RUN grep -qF '"version": "314.0.8"' crates/tv-server/python.json
ADD --checksum=sha256:1f256ecad192880510e84ad60474eab7589218784b9a50bc7ceee34c2b91f1d5 \
    https://raw.githubusercontent.com/pyodide/pyodide/314.0.8/LICENSE /python/1.txt
ADD --checksum=sha256:b0e25a78cffb43f4d92de8b61ccfa1f1f98ecbc22330b54b5251e7b6ba010231 \
    https://raw.githubusercontent.com/python/cpython/v3.14.2/LICENSE /python/2.txt
COPY --from=web-licenses /web.txt /
RUN { cat /rust.txt; echo; cat /web.txt; \
      printf '\nLicences of ONNX Runtime 1.31.0\n===============================\n\n'; \
      cat /onnx/1.txt /onnx/2.txt; \
      printf '\nLicences of Pyodide 314.0.8 and Python 3.14.2\n====================================\n\n'; \
      cat /python/1.txt /python/2.txt; } > /THIRD_PARTY_LICENSES.txt
FROM scratch AS licenses-file
COPY --from=licenses /THIRD_PARTY_LICENSES.txt /

# Not part of the image: `docker build --target binary --output DIR .` writes the
# program and its notices, which is what a release archives.
FROM scratch AS binary
COPY --from=build /src/target/release/tokenveil /tokenveil
COPY LICENSE NOTICE tools/models/THIRD_PARTY.md /
COPY --from=licenses-file /THIRD_PARTY_LICENSES.txt /

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
# The upgrade brings the security fixes published since the base was pinned.
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends \
        ca-certificates tesseract-ocr tesseract-ocr-eng tesseract-ocr-fra \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --no-create-home --shell /usr/sbin/nologin tokenveil \
    && install -d -o tokenveil -g tokenveil -m 700 /data
COPY LICENSE NOTICE tools/models/THIRD_PARTY.md /usr/share/doc/tokenveil/
COPY --from=licenses-file /THIRD_PARTY_LICENSES.txt /usr/share/doc/tokenveil/
COPY --from=models / /usr/share/tokenveil/models/
COPY --from=python / /usr/share/tokenveil/python/
COPY --from=build /src/target/release/tokenveil /usr/local/bin/
ENV TOKENVEIL_DATA_DIR=/data TOKENVEIL_LISTEN=0.0.0.0:8500
USER 10001
VOLUME /data
EXPOSE 8500
HEALTHCHECK --interval=30s --timeout=6s --start-period=60s --start-interval=1s CMD ["tokenveil", "healthcheck"]
ENTRYPOINT ["tokenveil"]
CMD ["serve"]
