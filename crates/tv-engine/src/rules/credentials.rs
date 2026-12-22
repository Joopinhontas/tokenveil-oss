//! Passwords given away by the syntax around them: URLs, headers, commands,
//! SQL, sentences. Plain `key = value` pairs are read by [`crate::keyed`].

use crate::keys::is_label;
use crate::plausible::{is_reference, looks_generated, looks_like_password};
use crate::rule::{any, Rule};

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "password in a URL",
        entity: "PASSWORD",
        // The last @ before the path ends the password, which may contain one.
        pattern: r#"(?-u:\b)[A-Za-z][A-Za-z0-9+.-]{1,30}://[^\s:/@"'<>]*:(?P<v>[^\s/"'<>]+)@"#,
        check: |m| !is_reference(m.value()),
        finds: &[
            ("postgres://app:{w12}@db:5432/prod", "{w12}"),
            ("amqp://u:a@b{p6}@mq:5672", "a@b{p6}"),
            ("redis://:{w12}@cache", "{w12}"),
        ],
        ignores: &[
            "http://localhost:8080/x@v2",
            "https://${USER}:${PASS}@host",
            "http://user:{{ pass }}@host",
            "https://registry.example.com:5000/a@sha256:00",
        ],
    },
    Rule {
        name: "password with a slash in a URL",
        entity: "PASSWORD",
        pattern: r#"(?-u:\b)[A-Za-z][A-Za-z0-9+.-]{1,30}://[^\s:/@"'<>]*:(?P<v>[^\s@"'<>]*/[^\s@"'<>]*)@[A-Za-z0-9]"#,
        check: |m| {
            let port = m.value().split('/').next().unwrap_or_default();
            !port.bytes().all(|b| b.is_ascii_digit()) && !is_reference(m.value())
        },
        finds: &[("mysql://app:ab/{w10}@db/prod", "ab/{w10}")],
        ignores: &["http://localhost:8080/pkg@v2", "http://h:8080//x@y"],
    },
    Rule {
        name: "token as the user of a URL",
        entity: "API_SECRET",
        pattern: r#"(?-u:\b)[A-Za-z][A-Za-z0-9+.-]{1,30}://(?P<v>[^\s:/@"'<>]{16,})(?::x-oauth-basic|:)?@"#,
        check: |m| looks_generated(m.value()),
        finds: &[("https://{h32}@o81612.ingest.example.io/42", "{h32}")],
        ignores: &[
            "ssh://deployment-account@host",
            "https://${TOKEN_FOR_THE_MIRROR}@host",
        ],
    },
    Rule {
        name: "Authorization header",
        entity: "API_SECRET",
        pattern: concat!(
            r#"(?i)authorization["']?\s*[:=,]\s*["'`]?"#,
            r"(?:(?:basic|bearer|token|apikey|api-key|digest|negotiate|ntlm|splunk|key|aws4-hmac-sha256)[ +:]+)?",
            r#"(?P<v>[^\s"'`]{6,})"#,
        ),
        check: |m| !is_reference(m.value()) && is_credential(m.value()),
        finds: &[
            ("Authorization: Basic {w20}==", "{w20}=="),
            ("-H 'authorization: token {w40}' https://x", "{w40}"),
            (r#"{"Authorization": "Bearer {w30}"}"#, "{w30}"),
            ("Authorization: {w30}", "{w30}"),
        ],
        ignores: &[
            "Authorization: Bearer $TOKEN",
            "Authorization: Bearer <token>",
            "headers.authorization = buildHeader(user)",
            "authorization: required",
        ],
    },
    Rule {
        name: "bearer token without its header",
        entity: "API_SECRET",
        pattern: r"(?i)(?-u:\b)bearer[ :=]+(?P<v>[A-Za-z0-9._~+/-]{12,}=*)",
        check: |m| is_credential(m.value()),
        finds: &[("sent bearer {w32} to it", "{w32}")],
        ignores: &[
            "the bearer authentication scheme",
            "Bearer authentication-required",
        ],
    },
    Rule {
        name: "cookies",
        entity: "API_SECRET",
        pattern: r#"(?i)(?-u:\b)(?:[\w.-]*(?:sess|sid|token|auth|csrf|xsrf|jwt|remember|secret)[\w.-]*)=(?P<v>[^\s;,"'&]{8,})"#,
        check: |m| {
            let line = m.before(4000);
            let line = line.rsplit('\n').next().unwrap_or_default().to_lowercase();
            line.contains("cookie") && !is_reference(m.value())
        },
        finds: &[
            ("Cookie: theme=dark; sessionid={w32}", "{w32}"),
            ("Set-Cookie: JSESSIONID={h32}; Path=/", "{h32}"),
        ],
        ignores: &[
            "Cookie: theme=dark; lang=fr",
            "document.cookie = 'token=' + token",
        ],
    },
    Rule {
        name: "password glued to a short flag",
        entity: "PASSWORD",
        pattern: concat!(
            r"(?-u:\b)(?:mysql|mysqldump|mysqladmin|mysqlimport|mysqlsh|mariadb|mariadb-dump|7z[ar]?|rar|unrar)(?-u:\b)",
            r#"[^\n|;&]*?\s-p(?:'(?P<a>[^'\n]+)'|"(?P<b>[^"\n]+)"|(?P<v>[^\s'"|;&<>-][^\s'"|;&<>]*))"#,
        ),
        check: |m| !is_reference(m.value()),
        finds: &[
            ("mysql -u root -p{p14} clients", "{p14}"),
            ("mysqldump -h db -u x -p'a b{p6}' shop > f", "a b{p6}"),
            ("7z x -p{w10} f.7z", "{w10}"),
        ],
        ignores: &[
            "mysql -u root -p clients",
            "mysql -u root -p$PASS db",
            "docker run -p8080:80 mysql",
        ],
    },
    Rule {
        name: "password after a flag",
        entity: "PASSWORD",
        pattern: concat!(
            r"(?-u:\b)(?:(?:sshpass|mongo|mongosh|mongodump|mongorestore|htpasswd)(?-u:\b)[^\n|;&]*?\s-p",
            r"|(?:docker|podman|helm|az|oc|skopeo|cf|jf|nerdctl)(?-u:\b)[^\n|;&]*?(?-u:\b)login(?-u:\b)[^\n|;&]*?\s-p",
            r"|redis-cli(?-u:\b)[^\n|;&]*?\s(?:-a|--pass)|ldap\w+(?-u:\b)[^\n|;&]*?\s-w|(?:un)?zip(?-u:\b)[^\n|;&]*?\s-P",
            r"|(?:sqlcmd|bcp)(?-u:\b)[^\n|;&]*?\s-P|impacket-\w+[^\n|;&]*?\s-p|(?:nxc|crackmapexec|evil-winrm)(?-u:\b)[^\n|;&]*?\s-p",
            r"|openssl(?-u:\b)[^\n|;&]*?\s-pass(?:in|out)?\s+pass)",
            r#"[ =:]+(?:'(?P<a>[^'\n]+)'|"(?P<b>[^"\n]+)"|(?P<v>[^\s'"|;&<>-][^\s'"|;&<>]*))"#,
        ),
        check: |m| !is_reference(m.value()),
        finds: &[
            ("sshpass -p '{p14}' ssh a@b", "{p14}"),
            ("redis-cli -h x -a {w18} ping", "{w18}"),
            ("ldapsearch -x -D cn=admin -w {p14} -b dc=x", "{p14}"),
            ("openssl enc -pass pass:{p14} -in f", "{p14}"),
            ("docker login -u ci -p {w20} reg", "{w20}"),
        ],
        ignores: &[
            "docker run -p 8080:80 nginx",
            "sshpass -p \"$PASS\" ssh a@b",
            "unzip -P",
        ],
    },
    Rule {
        name: "user:password argument",
        entity: "PASSWORD",
        pattern: concat!(
            r"(?-u:\b)(?:curl|wget|http|https|httpie|xh|smbclient|kinit)(?-u:\b)[^\n|;]*?\s",
            r"-(?:u|U|a|-user|-proxy-user|-auth)",
            r#"[ =]*["']?[^\s:%"']+[:%](?P<v>[^\s"']+)"#,
        ),
        check: |m| !is_reference(m.value()),
        finds: &[
            ("curl {-1}u admin:{p14} https://x", "{p14}"),
            ("curl -s {-2}user 'admin:{p14}' https://x", "{p14}"),
        ],
        ignores: &[
            "curl {-1}u admin https://x",
            "curl {-1}u $USER:$PASS https://x",
        ],
    },
    Rule {
        name: "password piped to a command",
        entity: "PASSWORD",
        pattern: r#"(?-u:\b)(?:echo|printf)\s+(?:-\w+\s+)*(?:'(?P<a>[^'\n]+)'|"(?P<b>[^"\n]+)"|(?P<v>[^\s'"|]+))\s*\|\s*(?:sudo\s+)*(?:-S|(?:sudo -S|passwd|chpasswd|docker login|podman login|gpg|openssl|kinit|su|cryptsetup)(?-u:\b))"#,
        check: |m| !is_reference(m.value()),
        finds: &[
            ("echo '{p14}' | sudo -S ls", "{p14}"),
            ("echo {w20} | docker login -u x --password-stdin", "{w20}"),
            ("echo 'bob:{p12}' | chpasswd", "bob:{p12}"),
        ],
        ignores: &["echo \"$TOKEN\" | docker login -u x", "echo hello | tee f"],
    },
    Rule {
        name: "password set by SQL or a server directive",
        entity: "PASSWORD",
        pattern: concat!(
            r"(?i)(?-u:\b)(?:identified\s+(?:with\s+\S+\s+)?(?:by|as)(?:\s+password)?|password\s*(?:=\s*)?|requirepass|masterauth|old_password|enable\s+secret(?:\s+\d)?|enable\s+password(?:\s+\d)?)",
            r"\s*\(?\s*",
            r#"(?:'(?P<a>(?:[^'\n]|'')+)'|"(?P<b>[^"\n]+)"|(?P<v>[^\s'"();,=]{6,}))"#,
        ),
        check: |m| {
            let quoted = m.after(1).starts_with(['\'', '"']);
            // "PASSWORD_MIN_LENGTH:12", "Is the password encrypted?"
            let glued = m.before(1).ends_with(char::is_alphabetic);
            let word = m.value().trim_end_matches(['?', '!']);
            if glued || !quoted && word.chars().all(char::is_alphabetic) {
                return false;
            }
            !is_reference(m.value())
                && !is_label(m.value())
                && (quoted && !m.value().contains(' ') || looks_like_password(m.value()))
        },
        finds: &[
            ("CREATE USER app WITH PASSWORD '{p14}';", "{p14}"),
            ("ALTER USER x IDENTIFIED BY \"{p14}\"", "{p14}"),
            ("SET PASSWORD FOR 'x'@'%' = PASSWORD('{p14}')", "{p14}"),
            ("requirepass {w24}", "{w24}"),
        ],
        ignores: &[
            "password required for login",
            "PASSWORD 'Forgot your password ?'",
            "password reset-link",
        ],
    },
    Rule {
        name: "netrc entry",
        entity: "PASSWORD",
        pattern: r"(?-u:\b)(?:machine|default|login)\s+\S+\s+(?:login\s+\S+\s+)?password\s+(?P<v>\S+)",
        check: any,
        finds: &[("machine h login u password {p14}", "{p14}")],
        ignores: &["default password"],
    },
    Rule {
        name: "pgpass entry",
        entity: "PASSWORD",
        pattern: r"(?m)^(?:[A-Za-z*][\w.*-]*|\d+\.\d+\.\d+\.\d+):(?:\d{2,5}|\*):[^:\s]+:[^:\s]+:(?P<v>\S+)$",
        check: |m| !is_reference(m.value()),
        finds: &[("db.corp:5432:shop:app:{p14}", "{p14}")],
        ignores: &["app:8080:80:tcp", "src/main.rs:12:5: error"],
    },
    Rule {
        name: "password named after its value",
        entity: "PASSWORD",
        pattern: r#"(?i)["'`«]?(?P<v>[^\s"'`«»]{6,})["'`»]?\s+(?:as|is|comme|est)\s+(?:the|my|your|our|his|her|a|le|mon|votre|notre|son|un)\s+(?:\w+\s+){0,2}(?:password|passphrase|pass|token|secret|api key|mot de passe|mdp|jeton|code)"#,
        check: |m| looks_like_password(m.value()) && !is_reference(m.value()),
        finds: &[("use {p14} as the password for staging", "{p14}")],
        ignores: &["use this string as the password"],
    },
    Rule {
        name: "login and password pair",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:identifiants?|credentials?|creds|login|logins|acc[eè]s|connexion|access|compte|account)(?:\s+\S+){0,3}?\s*:\s*[^\s/:|]{2,64}(?:\s+/\s+|\s*[:|]\s*)(?P<v>[^\s]{4,})",
        check: |m| looks_like_password(m.value()) && !is_reference(m.value()),
        finds: &[
            ("identifiants : admin / {p14}", "{p14}"),
            ("creds: bob:{p14}", "{p14}"),
        ],
        ignores: &["login : POST /api/v1/login2", "access: read / write"],
    },
    Rule {
        name: "code given in a sentence",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:pin|otp|2fa|mfa|digicode|code (?:pin|secret|confidentiel|d'acc[eè]s|de v[eé]rification|de s[eé]curit[eé])|(?:verification|security|access|login|one-time|door|gate) code|passcode)(?:\s+(?:code|is|est|c'est|actuel|current|still|now|always|toujours|encore|maintenant|désormais|was|était))*\s*[:=]?\s*(?P<v>\d{4,8}|\d{3} \d{3})(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[
            ("my PIN is 7255 and", "7255"),
            ("Code PIN : 4821", "4821"),
            ("your verification code is 482 193", "482 193"),
            ("the door code is still 7731, unless", "7731"),
        ],
        ignores: &["pin 12 of the connector", "spin 1234"],
    },
];

/// Whether a value is more than a word of the HTTP vocabulary or of code.
fn is_credential(value: &str) -> bool {
    value.len() >= 16 && looks_generated(value)
        || value.ends_with('=')
        || value.len() >= 8 && looks_like_password(value)
}
