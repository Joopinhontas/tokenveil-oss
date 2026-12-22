//! Keys and tokens recognisable by their shape alone, wherever they appear.

use crate::plausible::looks_generated;
use crate::rule::{any, Match, Rule};

/// Keys long and distinctive enough to be recognised across a line break.
pub(crate) const SHAPES: &[Rule] = &[
    Rule {
        name: "prefixes that belong to one provider",
        entity: "API_SECRET",
        pattern: concat!(
            r"(?:gh[pousr]_[A-Za-z0-9]{20,255}|github_pat_[A-Za-z0-9_]{20,255}",
            r"|gl(?:pat|dt|rt|cbt|ptt|ft|imt|agent|soat|ffct|oas)-[A-Za-z0-9_-]{16,}(?:\.[A-Za-z0-9_.-]+[A-Za-z0-9])?",
            r"|xox[a-z](?:\.xox[a-z])?-[A-Za-z0-9-]{10,}|xapp-\d-[A-Za-z0-9-]{10,}",
            r"|(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{10,}|whsec_[A-Za-z0-9+/=]{16,}",
            r"|AIza[A-Za-z0-9_-]{30,}|ya29\.[A-Za-z0-9_-]{20,}|GOCSPX-[A-Za-z0-9_-]{20,}",
            r"|npm_[A-Za-z0-9]{30,}|pypi-[A-Za-z0-9_-]{40,}|rubygems_[a-f0-9]{40,}",
            r"|dckr_[a-z]{3}_[A-Za-z0-9_-]{20,}|do[opr]_v1_[a-f0-9]{40,}",
            r"|SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{20,}|xkeysib-[a-f0-9]{40,}-[A-Za-z0-9]{10,}",
            r"|shp(?:at|ca|pa|ss|tka)_[A-Fa-f0-9]{30,}|sq0[a-z]{3}-[A-Za-z0-9_-]{20,}",
            r"|dapi[a-f0-9]{32}(?:-\d)?|gl(?:c|sa)_[A-Za-z0-9+/=_]{30,}|hv[sbr]\.[A-Za-z0-9_-]{20,}",
            r"|lin_(?:api|oauth)_[A-Za-z0-9]{30,}|ntn_[A-Za-z0-9]{40,}|fig[a-z]_[A-Za-z0-9_-]{30,}",
            r"|PMAK-[a-f0-9]{24}-[a-f0-9]{30,}|NRAK-[A-Z0-9]{25,}|NRII-[A-Za-z0-9_-]{30,}",
            r"|dp\.(?:pt|st|ct|sa|scim|audit)\.[A-Za-z0-9_.-]{30,}|tskey-[a-z]+-[A-Za-z0-9_-]{15,}",
            r"|sb_secret_[A-Za-z0-9_-]{20,}|sbp_[a-f0-9]{40,}|sntry[su]_[A-Za-z0-9+/=_-]{30,}",
            r"|AT[AC]TT3[A-Za-z0-9_=-]{40,}|HRKU-[A-Za-z0-9_-]{30,}|FlyV1 [A-Za-z0-9+/=_,-]{30,}",
            r"|pscale_[a-z]+_[A-Za-z0-9_.-]{30,}|dt0[a-z]\d{2}\.[A-Z0-9]{20,}\.[A-Z0-9]{40,}",
            r"|[A-Za-z0-9]{14}\.atlasv1\.[A-Za-z0-9_-]{50,}|pat[A-Za-z0-9]{14}\.[a-f0-9]{60,}",
            r"|v1\.0-[a-f0-9]{24}-[a-f0-9]{100,}|\d{8,10}:AA[A-Za-z0-9_-]{32,})",
        ),
        check: any,
        finds: &[
            ("a ghp_{w36}, b", "ghp_{w36}"),
            ("(github_pat_{w22}_{w59})", "github_pat_{w22}_{w59}"),
            ("token glpat-{w20}.", "glpat-{w20}"),
            ("xoxb-{d12}-{d12}-{w24}", "xoxb-{d12}-{d12}-{w24}"),
            ("k=sk_live_{w24}&x", "sk_live_{w24}"),
            ("AIza{w35}", "AIza{w35}"),
            ("npm_{w36}", "npm_{w36}"),
            ("SG.{w22}.{w43}", "SG.{w22}.{w43}"),
            ("shpat_{h32}", "shpat_{h32}"),
            ("hvs.{w24}", "hvs.{w24}"),
            ("bot{d9}:AA{w33}/x", "{d9}:AA{w33}"),
            ("x_tskey-auth-{w17}-{w32}", "tskey-auth-{w17}-{w32}"),
        ],
        ignores: &[
            "npm_config_registry",
            "sk_live_x",
            "github_pat_",
            "dapifield",
        ],
    },
    Rule {
        name: "short provider prefixes, as whole words",
        entity: "API_SECRET",
        pattern: concat!(
            r"(?-u:\b)(?:(?:AKIA|ASIA|AROA|AIDA|AGPA|AIPA|ANPA|ANVA|ABIA|ACCA|ASCA)[A-Z0-9]{16}",
            r"|(?:SK|AC)[0-9a-f]{32}|key-[0-9a-f]{32}|[0-9a-f]{32}-us\d{1,2}",
            r"|hf_[A-Za-z0-9]{30,}|gsk_[A-Za-z0-9]{30,}|xai-[A-Za-z0-9]{40,}|pplx-[A-Za-z0-9]{40,}",
            r"|r8_[A-Za-z0-9]{30,}|nfp_[A-Za-z0-9]{30,}|re_[A-Za-z0-9]{6,}_[A-Za-z0-9]{16,}",
            r"|pul-[a-f0-9]{40}|EAA[A-Za-z0-9]{60,}|1//0[A-Za-z0-9_-]{30,}",
            r"|[MNO][A-Za-z0-9_-]{22,28}\.[A-Za-z0-9_-]{6}\.[A-Za-z0-9_-]{27,}",
            r")(?-u:\b)",
        ),
        check: any,
        finds: &[
            ("id AKIA{A16} end", "AKIA{A16}"),
            ("hf_{w34}", "hf_{w34}"),
            ("SK{h32}", "SK{h32}"),
        ],
        ignores: &["AKIAlowercase1234567", "key-value pairs", "hf_hub_download"],
    },
    Rule {
        name: "sk- keys",
        entity: "API_SECRET",
        pattern: r"(?-u:\b)sk-[A-Za-z0-9_-]{16,}",
        check: |m| mixes_letters_and_digits(m.value()),
        finds: &[
            ("OPENAI sk-proj-{w40} x", "sk-proj-{w40}"),
            ("sk-ant-api03-{w60}-{w20}AA", "sk-ant-api03-{w60}-{w20}AA"),
        ],
        ignores: &[
            ".sk-folding-cube-animation-delay",
            "task-12345678901234567890",
        ],
    },
    Rule {
        name: "JSON web tokens",
        entity: "API_SECRET",
        pattern: r"eyJ[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*){1,4}",
        check: any,
        finds: &[
            ("jwt eyJ{w20}.eyJ{w40}.{w43} ok", "eyJ{w20}.eyJ{w40}.{w43}"),
            ("eyJ{w20}.eyJ{w40}", "eyJ{w20}.eyJ{w40}"),
        ],
        ignores: &["eyJ"],
    },
];

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "private key block, complete or cut",
        entity: "PRIVATE_KEY",
        pattern: concat!(
            r"-----BEGIN [A-Z0-9 ]{0,30}PRIVATE KEY(?: BLOCK)?-----",
            // Header lines, then base64 lines, whatever escapes or quotes
            // surround them in a JSON, YAML or source file.
            r"(?:(?:\s|\\[nrt]|[>|\x22'`+#*,])*(?:[A-Za-z-]{4,20}: [^\n\\]{1,100}|[A-Za-z0-9+/=]{16,}))*",
            r"(?:(?:\s|\\[nrt]|[>|\x22'`+#*,])*[A-Za-z0-9+/=]{0,64}",
            r"(?:\s|\\[nrt]|[>|\x22'`+#*,])*-----END [A-Z0-9 ]{0,30}PRIVATE KEY(?: BLOCK)?-----)?",
        ),
        check: any,
        finds: &[
            (
                "x {-5}BEGIN RSA PRIVATE KEY{-5}\n{w64}\n{w64}\nab==\n{-5}END RSA PRIVATE KEY{-5} y",
                "{-5}BEGIN RSA PRIVATE KEY{-5}\n{w64}\n{w64}\nab==\n{-5}END RSA PRIVATE KEY{-5}",
            ),
            (
                r#"k = "{-5}BEGIN PRIVATE KEY{-5}\n{w64}\n{-5}END PRIVATE KEY{-5}\n""#,
                r"{-5}BEGIN PRIVATE KEY{-5}\n{w64}\n{-5}END PRIVATE KEY{-5}",
            ),
            (
                "{-5}BEGIN EC PRIVATE KEY{-5}\n{w64}\n{w40}\nthen the log stops",
                "{-5}BEGIN EC PRIVATE KEY{-5}\n{w64}\n{w40}",
            ),
            (
                "{-5}BEGIN PGP PRIVATE KEY BLOCK{-5}\nVersion: GnuPG v2\n\n{w64}\n=ab12\n{-5}END PGP PRIVATE KEY BLOCK{-5}",
                "{-5}BEGIN PGP PRIVATE KEY BLOCK{-5}\nVersion: GnuPG v2\n\n{w64}\n=ab12\n{-5}END PGP PRIVATE KEY BLOCK{-5}",
            ),
        ],
        ignores: &["-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA\n-----END PUBLIC KEY-----"],
    },
    Rule {
        name: "end of a private key block, start missing",
        entity: "PRIVATE_KEY",
        pattern: r"(?:[A-Za-z0-9+/=]{16,}(?:\s|\\[nr])+)+[A-Za-z0-9+/=]{0,64}\s*-----END [A-Z0-9 ]{0,30}PRIVATE KEY(?: BLOCK)?-----",
        check: any,
        finds: &[(
            "{w64}\n{w30}\n{-5}END RSA PRIVATE KEY{-5}",
            "{w64}\n{w30}\n{-5}END RSA PRIVATE KEY{-5}",
        )],
        ignores: &[],
    },
    Rule {
        name: "single-line private keys",
        entity: "PRIVATE_KEY",
        pattern: r"(?:AGE-SECRET-KEY-1[A-Z0-9]{40,}|Private-Lines: \d+\s+(?P<v>(?:[A-Za-z0-9+/=]{16,}\s*)+))",
        check: any,
        finds: &[
            ("age: AGE-SECRET-KEY-1{A58}", "AGE-SECRET-KEY-1{A58}"),
            ("Private-Lines: 1\n{w64}", "{w64}"),
        ],
        ignores: &["age1qyqszqgpqyqszqgpqyqszqgp"],
    },
    Rule {
        name: "unknown provider, conventional prefix",
        entity: "API_SECRET",
        pattern: r"(?-u:\b)[a-z][a-z0-9]{1,9}[_-](?:[a-z]{2,8}[_-])?(?:live|prod|test|secret|api|apikey|pat|key|token|oat|auth)[_-][A-Za-z0-9]{20,}(?-u:\b)",
        check: |m| mixes_letters_and_digits(m.value()),
        finds: &[("acme_live_{w32}", "acme_live_{w32}")],
        ignores: &["my_test_internationalization", "update-key-0123"],
    },
    Rule {
        name: "chat webhooks",
        entity: "API_SECRET",
        pattern: r"(?i)(?:hooks\.slack\.com/(?:services|workflows|triggers)|discord(?:app)?\.com/api(?:/v\d+)?/webhooks|webhook\.office\.com/webhookb2|api\.telegram\.org/bot)/?(?P<v>[A-Za-z0-9/_@:-]{16,})",
        check: any,
        finds: &[
            ("https://hooks.slack.com/services/T{A8}/B{A8}/{w24}", "T{A8}/B{A8}/{w24}"),
            ("https://discord.com/api/webhooks/{d18}/{w60}", "{d18}/{w60}"),
        ],
        ignores: &["https://hooks.slack.com/services/"],
    },
    Rule {
        name: "password hashes",
        entity: "PASSWORD",
        pattern: concat!(
            r"(?:\$(?:1|2[abxy]?|5|6|7|y|apr1|argon2(?:id|i|d)|pbkdf2[a-z0-9-]*|scrypt)\$[A-Za-z0-9./$=,+-]{20,}",
            r"|pbkdf2_sha\d+\$\d+\$[A-Za-z0-9./$=+]{20,}|\{S?SHA\d*\}[A-Za-z0-9+/=]{20,})",
        ),
        check: any,
        finds: &[
            ("root:$6${w8}${w60}:19000:", "$6${w8}${w60}"),
            ("$2b$12${w53}", "$2b$12${w53}"),
        ],
        ignores: &["$1 and $2", "$5.99"],
    },
    Rule {
        name: "long hexadecimal value without explanation",
        entity: "API_SECRET",
        pattern: r"(?-u:\b)(?:[0-9a-f]{32,256}|[0-9A-F]{32,256})(?-u:\b)",
        check: |m| {
            // 40 digits is a git commit, often listed without a word about it.
            m.value().len() != 40 && mixes_letters_and_digits(m.value()) && !is_named_digest(m)
        },
        finds: &[("{h64}", "{h64}"), ("the other one: {h32}", "{h32}")],
        ignores: &[
            "nginx@sha256:07996d968d1e39faa7eb12f853afa27590d1c80352a7c8657fbed11186e675da",
            "etag: \"71e3985c1167a7ff132a44dc0d108501\"",
            "commit 32798586053fa22b879a839a29b00008f10cae40",
            "07996d968d1e39faa7eb12f853afa27590d1c80352a7c8657fbed11186e675da  file.tar.gz",
            "trace_id=71e3985c1167a7ff132a44dc0d108501",
        ],
    },
    Rule {
        name: "long random value without explanation",
        entity: "API_SECRET",
        pattern: r"(?-u:\b)[A-Za-z0-9_-]{32,512}(?-u:\b)",
        check: |m| {
            let value = m.value();
            let mixed = value.contains(|c: char| c.is_ascii_uppercase())
                && value.contains(|c: char| c.is_ascii_lowercase());
            mixed && looks_generated(value) && !is_named_digest(m) && !is_encoded_data(m)
        },
        finds: &[("copied {w40} from it", "{w40}")],
        ignores: &[
            "AbstractAuthenticationProcessingFilterConfigurer2",
            "test_User_can_login_with_2_valid_credentials",
            "\"integrity\": \"sha512-{w44}\"",
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{w40}",
            "src=\"data:image/png;base64,iVBORw0KGgo{w40}\"",
        ],
    },
];

/// Whether the text says that the value is a digest or an identifier. These
/// are everywhere in build logs and lock files and give nothing away.
#[rustfmt::skip]
fn is_named_digest(m: &Match) -> bool {
    const NAMES: &[&str] = &[
        "sha", "sha1", "sha256", "sha384", "sha512", "md5", "digest", "checksum", "etag", "hash", "commit", "index", "tree", "parent",
        "blob", "revision", "rev", "integrity", "fingerprint", "trace", "traceid", "span", "requestid", "container", "image", "layer",
        "cache", "build", "h1", "traceparent", "id", "uuid", "guid", "object", "crc", "blake2", "blake3", "resolved", "empreinte", "version", "ref",
    ];
    let before = m.before(60);
    let line = before.rsplit('\n').next().unwrap_or_default().to_lowercase();
    let listed = m.after(3).starts_with("  ") && m.after(3).trim_start().len() == 1;
    let named = line
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .rev()
        .filter(|word| !word.is_empty())
        .take(3)
        .any(|word| NAMES.contains(&word) || ["_id", "hash", "digest"].iter().any(|end| word.ends_with(end)));
    // "md5 of the empty string is ..."
    let explained = line
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| ["md5", "sha1", "sha256", "sha512", "checksum"].contains(&word));
    listed || named || explained
}

/// Base64 of images, certificates and public keys.
fn is_encoded_data(m: &Match) -> bool {
    let before = m.before(40);
    let run = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || "+/=".contains(c));
    m.value().starts_with("AAAA")
        || run.ends_with("base64,")
        || before.ends_with(['+', '/'])
        || m.after(1).starts_with(['+', '/'])
}

pub(crate) fn mixes_letters_and_digits(value: &str) -> bool {
    value.bytes().any(|b| b.is_ascii_digit()) && value.bytes().any(|b| b.is_ascii_alphabetic())
}
