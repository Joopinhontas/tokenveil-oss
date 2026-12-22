# PrivAiTe 0.8.5 (commit 78a14da), preset `onnx` (the default, and the quick-start preset of its README):
# Presidio (fr+en) + OpenAI privacy-filter ONNX, all baked into the image like its official Dockerfile.
# Built by bench/run.sh with --build-context repo=<PrivAiTe at the pinned commit>.
FROM python:3.13-slim@sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7
RUN apt-get update && apt-get install -y --no-install-recommends build-essential curl \
    && apt-get clean && find /var/lib/apt/lists -type f -delete
WORKDIR /app
ENV ORT_DISABLE_TELEMETRY=1 HF_HUB_DISABLE_TELEMETRY=1 LITELLM_LOCAL_MODEL_COST_MAP=True \
    PIP_NO_CACHE_DIR=1 PIP_DISABLE_PIP_VERSION_CHECK=1 PYTHONUNBUFFERED=1
COPY --from=repo pyproject.toml .
COPY --from=repo privaite/ privaite/
RUN pip install . \
    && python -m spacy download en_core_web_lg \
    && python -m spacy download fr_core_news_md
RUN useradd --create-home --uid 10001 privaite
ENV HF_HOME=/home/privaite/.cache/huggingface
USER privaite
RUN python -c "import os; from privaite.config.schema import OnnxDetectorConfig; from privaite.pii.detector_onnx import download_onnx_model; config = OnnxDetectorConfig(); download_onnx_model(repo_id=config.model_name, variant=os.environ.get('ONNX_VARIANT') or config.onnx_variant, revision=config.revision)" \
    && python -c "from privaite.config.schema import OnnxDetectorConfig; from transformers import AutoTokenizer; config = OnnxDetectorConfig(); AutoTokenizer.from_pretrained(config.model_name, revision=config.revision, trust_remote_code=config.trust_remote_code)"
COPY --from=repo config/ config/
COPY adapter.py /app/adapter.py
ENV HF_HUB_OFFLINE=1 TRANSFORMERS_OFFLINE=1 OPENAI_API_KEY=unused PRIVAITE_API_KEYS=unused
ENTRYPOINT ["python", "-I", "/app/adapter.py"]
