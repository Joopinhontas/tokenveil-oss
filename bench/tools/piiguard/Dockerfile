# PII Guard (watt-mind/pii-guard), local detection: rules + its published NER (fast mode, the product default).
# Built by bench/run.sh with --build-context repo=<pii-guard at the pinned commit>.
FROM ghcr.io/astral-sh/uv:0.13.7-python3.12-trixie-slim AS build
ENV UV_COMPILE_BYTECODE=1 UV_LINK_MODE=copy UV_PYTHON_DOWNLOADS=0
WORKDIR /app
COPY --from=repo pyproject.toml uv.lock README.md LICENSE NOTICE ./
COPY --from=repo src ./src
# Locked dependencies (CPU torch through uv.lock). No extras: the NER is a base dependency.
RUN uv sync --locked --no-dev --no-editable \
    && uv pip install --python /app/.venv/bin/python lingua-language-detector==2.1.1
# The published NER model (watt-mind/pii-guard-ner-xlmr-base, pinned revision, SHA-256 checked by the tool)
# is downloaded INTO the image at build time.
ENV PII_GUARD_MODELS_DIR=/app/models HF_HOME=/app/hf-cache
RUN mkdir -p /app/models /app/hf-cache \
    && /app/.venv/bin/python -m pii_guard.detect.ner_resolve fetch \
    && /app/.venv/bin/python -m pii_guard.detect.ner_resolve status

FROM python:3.12-slim-trixie AS runtime
RUN useradd --create-home --uid 10001 runner
COPY --from=build /app/.venv /app/.venv
COPY --from=build /app/models /app/models
COPY --from=build /app/hf-cache /app/hf-cache
COPY adapter.py /app/adapter.py
ENV PATH="/app/.venv/bin:$PATH" PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1 \
    PII_GUARD_MODELS_DIR=/app/models HF_HOME=/app/hf-cache HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 \
    HF_HUB_DISABLE_TELEMETRY=1 PII_GUARD_NER_FALLBACK=cached
USER runner
WORKDIR /app
ENTRYPOINT ["python", "-I", "/app/adapter.py"]
