# pii-roundtrip 1.4.0 (commit b31098a), English install of its README: extra `gliner`
# (rules + GLiNER Guard Omni + GLiNER2-PII). The tool has no French (ru and en-GB only).
# Built by bench/run.sh with --build-context repo=<pii-roundtrip at the pinned commit>.
FROM python:3.12-slim-bookworm
ENV PIP_NO_CACHE_DIR=1 PIP_DISABLE_PIP_VERSION_CHECK=1 PYTHONUNBUFFERED=1 HF_HOME=/opt/hf
RUN pip install torch==2.14.1 --index-url https://download.pytorch.org/whl/cpu
COPY --from=repo . /src
RUN pip install "/src[gliner]"
# models downloaded once INTO the image (official command)
RUN pii-roundtrip download-models && chmod -R a+rX /opt/hf
RUN useradd --create-home --uid 10001 runner
COPY adapter.py /app/adapter.py
ENV HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 HF_HUB_DISABLE_TELEMETRY=1
USER runner
WORKDIR /app
ENTRYPOINT ["python", "-I", "/app/adapter.py"]
