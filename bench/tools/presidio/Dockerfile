# Presidio, default settings. Two images from this Dockerfile (bench/run.sh):
#   MODE=en   everything analysed in English, the LiteLLM default
#   MODE=auto language detected per text, French or English
FROM python:3.12-slim-bookworm
ARG MODE=en
ENV PIP_NO_CACHE_DIR=1 PIP_DISABLE_PIP_VERSION_CHECK=1 PYTHONUNBUFFERED=1 PRESIDIO_MODE=${MODE}
RUN pip install presidio-analyzer==2.2.366 presidio-anonymizer==2.2.366 \
    && pip install \
       https://github.com/explosion/spacy-models/releases/download/en_core_web_lg-3.8.0/en_core_web_lg-3.8.0-py3-none-any.whl \
    && if [ "$MODE" = "auto" ]; then \
         pip install https://github.com/explosion/spacy-models/releases/download/fr_core_news_lg-3.8.0/fr_core_news_lg-3.8.0-py3-none-any.whl \
         && pip install lingua-language-detector==2.1.1 ; \
       fi
# The Public Suffix List cache (tldextract, URL recognizer) is filled at build time, so that
# a run with --network none downloads nothing. Same list as the bundled fallback.
ENV TLDEXTRACT_CACHE=/opt/tldcache
RUN python -c "import tldextract; tldextract.TLDExtract(cache_dir='/opt/tldcache')('https://a.example.co.uk')" \
    && chmod -R a+rwX /opt/tldcache
RUN useradd --create-home --uid 10001 runner
COPY adapter.py /app/adapter.py
USER runner
WORKDIR /app
ENTRYPOINT ["python", "-I", "/app/adapter.py"]
