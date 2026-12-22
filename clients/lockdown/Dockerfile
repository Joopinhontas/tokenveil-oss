FROM node:22-trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git openssl ripgrep
# The versions this repository is tested with.
RUN npm install --global @anthropic-ai/claude-code@2.1.351 @openai/codex@0.142.0
COPY check.sh /usr/local/bin/tokenveil-check
# Put the address of your server in both files first.
COPY managed-settings.json /etc/claude-code/managed-settings.json
COPY managed_config.toml /etc/codex/managed_config.toml
USER node
CMD ["bash"]
