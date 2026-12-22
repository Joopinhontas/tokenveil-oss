# Configuration

<!-- Generated from crates/tokenveil/src/config.rs by: UPDATE_DOCS=1 cargo test -p tokenveil reference -->

Nothing here is required: the setup wizard and the administration pages are enough. These settings exist for automated deployments.

Each setting is read from its environment variable, or from a TOML file under its name in lowercase without the prefix: `TOKENVEIL_LOG_FORMAT=json` is the same as `log_format = "json"`. The file is given by `--config` or `TOKENVEIL_CONFIG`. The environment wins over the file, and both win over the administration pages, which then show the field as locked.

A secret can also be read from a file, named by the same variable followed by `_FILE`. An unknown name stops the start: a misspelt setting is never ignored.

| Variable | Default | Role |
|---|---|---|
| `TOKENVEIL_DATA_DIR` | `data` | Directory of the database, the generated master key and the backups. The image uses `/data`. |
| `TOKENVEIL_LISTEN` | `127.0.0.1:8500` | Address and port of the web server. The image uses `0.0.0.0:8500`. |
| `TOKENVEIL_MASTER_KEY_FILE` | not set | File holding the master key, for a key kept outside the data directory. Generated in the data directory when not set. |
| `TOKENVEIL_TLS_CERT_FILE` | not set | Certificate chain in PEM format, to serve HTTPS directly. |
| `TOKENVEIL_TLS_KEY_FILE` | not set | Private key of the certificate, in PEM format. |
| `TOKENVEIL_PUBLIC_URL` | not set | Address typed by the employees, such as `https://ai.example.com`. Needed for single sign-on, and to check HTTPS. |
| `TOKENVEIL_TRUSTED_PROXIES` | not set | Networks of the reverse proxies whose `X-Forwarded-*` headers are believed. When not set: this machine and, in a container, the containers of its networks. A proxy on another machine must be named here. |
| `TOKENVEIL_ADMIN_USERNAME` | not set | First administrator, created at the first start instead of showing a setup code. |
| `TOKENVEIL_ADMIN_PASSWORD` | not set | Password of the first administrator. Secret. |
| `TOKENVEIL_COMPANY_CONNECTION` | not set | Contract of the company with its AI provider, as a JSON document. See [Company contract](install/company-contract.md). Secret. |
| `TOKENVEIL_PERSONAL_ACCOUNTS` | not set | Providers for which employees may use an account of their own, such as `claude,openai`, or `none`. |
| `TOKENVEIL_LDAP` | not set | Directory of the employees, as a JSON document. See [LDAP and Active Directory](install/ldap.md). Secret. |
| `TOKENVEIL_OIDC` | not set | Single sign-on, as a JSON document. See [Single sign-on](install/sso.md). Secret. |
| `TOKENVEIL_MODELS_DIR` | not set | Directory of the detection models. Found without it in the image, and when `models` is next to the program. |
| `TOKENVEIL_DETECTION` | `default` | `light` leaves out the large model that looks again where a name may have been missed: 340 MB less to load, and more names left in clear. `maximum` has it read everything, about three times slower for little more. |
| `TOKENVEIL_PYTHON_DIR` | not set | Directory of the Python that the browsers of the employees run. Found without it in the image, and when `python` is next to the program. Without those files, code cannot be run: see [Tools](tools.md). |
| `TOKENVEIL_ALLOW_UNISOLATED_FILES` | `false` | Read files even where the system cannot isolate their reader (Linux before 5.13, or a container without Landlock and seccomp). A hostile file could then reach the data and the master key. Files are refused there otherwise. |
| `TOKENVEIL_HEAVY_ANALYSIS_BYTES` | not set | Bytes of new text from which an analysis is large: it then waits for one of `heavy_analyses` places, and the request is refused with 503 and `Retry-After` when none comes within a minute. Texts already analysed do not count. 131072 (128 KiB) when not set. |
| `TOKENVEIL_HEAVY_ANALYSES` | not set | Large analyses at the same time, chat, files and gateway together. Each one takes up to four processors and a few hundred megabytes. One for four processors, between 1 and 4, when not set. |
| `TOKENVEIL_LOG_FORMAT` | `text` | `text` for people, `json` for a log collector. |
| `TOKENVEIL_LOG_LEVEL` | `info` | `error`, `warn`, `info` or `debug`. No level ever prints a sensitive value. |
