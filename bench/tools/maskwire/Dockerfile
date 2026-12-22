# maskwire: its detection engine called directly (internal/detect), not the proxy.
# Built by bench/run.sh with --build-context repo=<maskwire at the pinned commit>.
FROM golang:1.27.4-bookworm AS build
WORKDIR /src
COPY --from=repo go.mod go.sum ./
RUN go mod download
COPY --from=repo cmd ./cmd
COPY --from=repo internal ./internal
COPY --from=repo pkg ./pkg
COPY adapter.go ./cmd/adapter/main.go
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /out/adapter ./cmd/adapter

FROM gcr.io/distroless/static-debian13:nonroot
COPY --from=build /out/adapter /usr/local/bin/adapter
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/adapter"]
