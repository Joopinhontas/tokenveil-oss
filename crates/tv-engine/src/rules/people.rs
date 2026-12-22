//! People and accounts, from the syntax around their names. Names in free
//! text are found by the model.

use crate::generic::is_surname_word;
use crate::keys::is_shared_account;
use crate::lexicon::{is_family, is_given};
use crate::names::TECHNOLOGY;
use crate::rule::{any, Match, Rule};
use crate::words::is_in_dictionary;

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "home directory",
        entity: "SYSTEM_USER",
        pattern: concat!(
            r"(?:/home/|/Users/|(?i:[A-Z]:(?:\\{1,4}|/)Users(?:\\{1,4}|/))|/var/(?:spool/)?mail/|/var/spool/cron/(?:crontabs/|tabs/)?",
            // WebDAV of Nextcloud, ownCloud, SabreDAV: the folders of each account.
            r"|/dav/(?:files|uploads|trashbin|versions|calendars|addressbooks(?:/users)?|principals/users|avatars)/)",
            r"(?P<v>[\p{L}\p{N}_][\p{L}\p{N}._@%-]*)",
        ),
        check: is_personal_account,
        finds: &[
            ("path /home/wcujlyk/projects/app/main.py", "wcujlyk"),
            (r"C:\Users\kvkijrs\Documents\report.docx", "kvkijrs"),
            (r"C:\\Users\\kvkijrs\\x", "kvkijrs"),
            (
                r#""MOVE /remote.php/dav/uploads/qzorven/web-file-upload-4f2a9c/.file HTTP/1.1" 201"#,
                "qzorven",
            ),
            ("PROPFIND /remote.php/dav/files/qzorven HTTP/1.1", "qzorven"),
            (
                "GET /remote.php/dav/trashbin/k.morvel/trash/a.jpg",
                "k.morvel",
            ),
            ("/remote.php/dav/principals/users/qzorven/", "qzorven"),
            ("ls -l /var/spool/cron/crontabs/hguilvot", "hguilvot"),
            ("Mail delivered to /var/spool/mail/sbenalo", "sbenalo"),
        ],
        ignores: &[
            "/home/node/app",
            "/Users/Shared/x",
            "/home/$USER",
            r"C:\Users\Public\x",
            r"C:\Users\All Users\x",
            r"C:\Users\Default\x",
            "/home/www-data/x",
            "/remote.php/dav/files/admin/",
            "/remote.php/dav/files/public",
            "/var/spool/cron/crontabs/root",
        ],
    },
    Rule {
        name: "account in the address of a forge or a site",
        entity: "SYSTEM_USER",
        pattern: concat!(
            r"(?:\.[a-z]{2,24}/(?:u/|@)|(?:^|[\s\x22'(=:,])~)",
            r"(?P<v>[\p{L}_][\p{L}\p{N}._-]{1,38})(?:/|$|[\s\x22'),;?#])",
        ),
        check: is_personal_account,
        finds: &[
            ("see https://forge.example.org/u/pmarchol", "pmarchol"),
            ("profile https://framagit.org/@abenoyt", "abenoyt"),
            ("served from ~qlebrin/public_html", "qlebrin"),
        ],
        // A page of a public site under `~name` is somebody's home page.
        ignores: &[
            "cd ~/projects",
            "https://example.org/u/admin",
            "~30min",
            "https://swtch.com/~rsc/regexp/",
        ],
    },
    Rule {
        name: "account in an authentication log",
        entity: "SYSTEM_USER",
        pattern: concat!(
            r"(?i)(?-u:\b)(?:(?:failed|accepted) [\w/-]+ for (?:invalid user |illegal user )?|invalid user |authentication failure for |session (?:opened|closed) for user ",
            r"|access denied for user ['\x22]?|login failed for (?:user )?['\x22]?|uid=\d+\(|(?:for|from|by) user ['\x22]?|for role ['\x22]|su(?:do)?(?:\[\d+\])?:\s+)",
            r"(?P<v>[\p{L}_][\p{L}\p{N}._@\\-]{1,63})",
        ),
        check: |m| {
            is_personal_account(m)
                && !matches!(
                    m.value(),
                    "pam_unix" | "from" | "with" | "is" | "in" | "pam" | "invalid" | "user"
                )
        },
        finds: &[
            (
                "Failed password for xkmuzly from 15.1.1.2 port 22",
                "xkmuzly",
            ),
            ("Access denied for user 'blonool'@'10.2.1.1'", "blonool"),
            ("sudo: jdupont : TTY=pts/0", "jdupont"),
            ("uid=1000(jdupont) gid=1000", "jdupont"),
        ],
        ignores: &[
            "Failed password for root from",
            "session opened for user www-data",
        ],
    },
    Rule {
        name: "Windows domain account",
        entity: "SYSTEM_USER",
        pattern: r"(?:^|[\s\x22'=:(])(?P<v>[A-Z][A-Z0-9-]{1,14}\\{1,2}[A-Za-z][A-Za-z0-9._-]{2,40})(?:$|[\s\x22',;:)])",
        check: |m| {
            let (domain, name) = m.value().split_once('\\').unwrap_or_default();
            !matches!(domain, "NT" | "BUILTIN" | "HKLM" | "HKCU" | "HKEY")
                && !is_shared_account(name.trim_start_matches('\\'))
        },
        finds: &[(r"logon by ACME\jdupont at", r"ACME\jdupont")],
        ignores: &[r"HKLM\Software", r"C:\Windows"],
    },
    Rule {
        name: "owner in a file listing",
        entity: "SYSTEM_USER",
        pattern: r"(?m)^[-dlbcps][-rwxsStT]{9}[.+@]?\s+\d+\s+(?P<v>[a-z_][\w.-]*)\s",
        check: is_personal_account,
        finds: &[("-rw-r--r-- 1 jdupont staff 12 x", "jdupont")],
        ignores: &["drwxr-xr-x 2 root root 4096 x"],
    },
    Rule {
        name: "name in front of an e-mail address",
        entity: "PERSON",
        pattern: r#"(?-u:\b)(?P<v>\p{Lu}[\p{L}'.-]*,?(?: [\p{L}][\p{L}'.-]*,?){1,4})"? ?<[^<>\s@]+@"#,
        check: any,
        finds: &[
            ("From: Marie-Laure Guérin <ml@x.fr>", "Marie-Laure Guérin"),
            ("Co-authored-by: Zoe de la Tour <z@x.fr>", "Zoe de la Tour"),
        ],
        ignores: &["a List<String> b@c"],
    },
    Rule {
        name: "name after a title",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?:M\.|MM\.|Mme|Mlle|Mr\.?|Mrs\.?|Ms\.?|Miss|Dr\.?|Pr\.?|Prof\.?|Maître|Monsieur|Madame|Mademoiselle|Docteur|Herr|Frau|Señor|Señora|Sr\.|Sra\.|Sig\.) (?P<v>\p{Lu}[\p{L}'-]+(?: (?:(?:de|du|des|la|le|van|von|der|den|di|da|el|ben|bin|al) ){0,3}\p{Lu}[\p{L}'-]+){0,3})",
        check: |m| {
            !matches!(
                m.value(),
                "Le" | "La" | "Les" | "Who" | "President" | "Président" | "Présidente"
            )
        },
        finds: &[
            ("Bonjour Mme Petit, votre", "Petit"),
            (
                "avec M. Jean-Marc de La Tour demain",
                "Jean-Marc de La Tour",
            ),
        ],
        ignores: &["Dr pepper", "Mr president"],
    },
    Rule {
        name: "people introducing themselves",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?i:my name is|je m'appelle|mon nom est|ich heiße|me llamo|mi chiamo|signé :?|signed by:?|sincerely,|regards,|cordialement,|bien à vous,)\s+(?P<v>\p{Lu}[\p{L}'-]+(?: (?:(?:de|du|la|le|van|von|der|el|ben) ){0,2}\p{Lu}[\p{L}'-]+){0,3})",
        check: any,
        finds: &[
            ("Bonjour, je m'appelle Anaïs Le Goff et", "Anaïs Le Goff"),
            ("Regards,\nKarim Benali", "Karim Benali"),
        ],
        ignores: &["my name is not important"],
    },
    Rule {
        name: "person greeted on a line of its own",
        entity: "PERSON",
        pattern: r"(?m)^[ \t>]*(?i:bonjour|bonsoir|salut|coucou|hello|hi|hey|dear|chère?|hallo|liebe[rs]?|hola|querid[oa]|ciao|car[oa]|olá|beste|hoi) (?P<v>\p{Lu}\p{Ll}{2,}(?:-\p{Lu}\p{Ll}+)?)[ \t]?[,!]?[ \t]*\r?$",
        check: |m| {
            let value = m.value().to_lowercase();
            !GREETED_GROUPS.contains(&value.as_str()) && !TECHNOLOGY.contains(&value.as_str())
        },
        finds: &[
            ("Bonsoir Capucine,\nLe dossier", "Capucine"),
            ("Dear Hope,\n\nThe", "Hope"),
        ],
        ignores: &[
            "Hello World!",
            "Bonjour Madame,\nle",
            "Hi Team,\nthe",
            "Hello Kubernetes",
        ],
    },
    Rule {
        name: "first name and surname glued into one word",
        entity: "PERSON",
        pattern: r"(?-u:\b)(?:\p{Ll}{4,}[._]\p{Ll}{4,}|\p{Lu}{4,}[-_]\p{Lu}{4,}|\p{Lu}\p{Ll}{3,}(?:\p{Lu}\p{Ll}+){1,2})(?-u:\b)",
        check: is_glued_name,
        finds: &[
            ("see kowalski_mireia here", "kowalski_mireia"),
            ("export MireiaKowalski.pdf", "MireiaKowalski"),
            ("/Partage/MIREIA-KOWALSKI/a", "MIREIA-KOWALSKI"),
        ],
        ignores: &["rose_garden", "import FastApi", "PostgreSql", "max.length"],
    },
    Rule {
        name: "initial and surname given as an account",
        entity: "SYSTEM_USER",
        pattern: r"(?i)(?-u:\b)(?:identifiant|login|username|user|compte|account|session|kennung|usuario)(?: (?:est|is|ist|es))?[ :=]+(?P<v>(?-i:[a-z]{1,2}\.[a-z]{3,20}\d{0,4}))(?-u:\b)",
        check: |m| {
            let name = m.value().split('.').nth(1).unwrap_or_default();
            let name = name.trim_end_matches(|c: char| c.is_ascii_digit());
            !m.after(1).starts_with(['.', '(', '/'])
                && (is_given(name) || is_surname_word(name) || !is_in_dictionary(name))
        },
        finds: &[("son identifiant est l.morvan3 et", "l.morvan3")],
        ignores: &["user e.target", "login fs.read()"],
    },
    Rule {
        name: "person's account on a public forge",
        entity: "SYSTEM_USER",
        pattern: r"(?-u:\b)(?:github|gitlab|bitbucket|codeberg)\.(?:com|org)[/:](?P<v>[A-Za-z][A-Za-z0-9-]{4,38})",
        check: |m| {
            // Go names its packages this way.
            let import = m.before(16).contains("\"git") && !m.before(24).contains("://");
            !import && has_full_name(m.value())
        },
        finds: &[
            ("cf github.com/solene-marchetti/outil", "solene-marchetti"),
            ("https://github.com/bkowalski42", "bkowalski42"),
        ],
        ignores: &[
            "github.com/torvalds/linux",
            "github.com/rust-lang/rust",
            "github.com/kubernetes/kubernetes",
            "github.com/home-assistant/core",
        ],
    },
    Rule {
        name: "assignee of a comment",
        entity: "SYSTEM_USER",
        pattern: r"(?-u:\b)(?:TODO|FIXME|XXX|HACK|NOTE)\(@?(?P<v>[a-z][\w.-]{2,})\)",
        check: is_personal_account,
        finds: &[("// TODO(jdupont): clean", "jdupont")],
        ignores: &["TODO(api): clean"],
    },
    Rule {
        name: "player of a game or a community, told by what they do to you",
        entity: "SYSTEM_USER",
        pattern: concat!(
            r"(?m)(?:^|[.!?:·|»\x22\]>\t-][ ]|\t)[ ]*(?P<v>[\p{L}\p{N}_][\p{L}\p{N}_.-]{1,28}[\p{L}\p{N}_])",
            r" (?:et (?:1 autre|\d+ autres) |and (?:1 other|\d+ others) )?",
            // French
            r"(?:a (?:accepté|refusé|décliné|relevé|mis|rejoint|tiré|joué|envoyé|battu|suivi|aimé|répondu|invité|défié|liké|commenté|offert|proposé|mentionné|réagi|partagé|publié|quitté|ouvert|fusionné|approuvé|identifié|ajouté|assigné)",
            r"|ont mis|te (?:défie|propose|fait|suit|répond|bat|mentionne)|t'(?:invite|a|envoie|offre)|vous a|veut devenir|demande à rejoindre|n'a plus assez|est en direct|s'est abonné|joue à",
            // English
            r"|accepted|declined|gave|challenges|challenged|invited|joined|wants to|offers you|sent you|played their|drew the|beat you|liked|follows you|followed you|replied|requested|took up|no longer has",
            r"|mentioned|commented|reacted|assigned|reviewed|approved|merged|pushed|opened|closed|starred|forked|shared|tagged you|subscribed|is now playing|is now live|is live|went live|started streaming|raided|gifted|cheered|left the|is typing",
            // German, Spanish, Italian, Dutch, Portuguese
            r"|hat (?:dich|dir|deinen|deine|dein|einen|eine|auf)|folgt dir|ist (?:dem|der|jetzt)|gefällt",
            r"|(?:te |le )?ha (?:mencionado|comentado|enviado|invitado|respondido|publicado|compartido|aceptado|reaccionado)|te sigue|se ha unido|le gusta",
            r"|ti ha|ha (?:commentato|messo|risposto|condiviso|pubblicato|accettato|reagito)|ti segue|si è unit[oa]",
            r"|heeft (?:je|jou|jouw|op|een|gereageerd)|volgt je|is (?:lid|live)",
            r"|(?:te )?(?:mencionou|comentou|curtiu|respondeu|enviou|compartilhou|começou a seguir|entrou no|aceitou|reagiu))(?:$|[^\p{L}])",
        ),
        check: is_player_handle,
        finds: &[
            ("xKrovex92 a accepté ton échange", "xKrovex92"),
            (
                "Lou_Bitz et 3 autres ont mis 🔥 à ta Légendaire",
                "Lou_Bitz",
            ),
            ("DjMarvoz te défie en blind test", "DjMarvoz"),
            (
                "Notifications · zorglub_77 challenges you to a blind test",
                "zorglub_77",
            ),
            ("dr4kzor mentioned you in #general", "dr4kzor"),
            ("NoxPhr3ak hat dich in #allgemein erwähnt", "NoxPhr3ak"),
            ("zKiwi_ te ha mencionado en #general", "zKiwi_"),
            ("Lumo99 ti ha menzionato in #generale", "Lumo99"),
            ("Bram_tje heeft je genoemd in #algemeen", "Bram_tje"),
            ("tiagoXP mencionou você em #geral", "tiagoXP"),
            ("kvn_dev opened pull request #412", "kvn_dev"),
        ],
        ignores: &[
            "Groove a accepté ton échange",
            "Yanis a accepté ton défi",
            "Daft Punk a accepté ton défi",
            "le service auth_v2 a refusé la connexion",
            "YouTube a accepté la vidéo",
            "Thomas mentioned you in #general",
            "JIRA-123 commented on by nobody",
            "v2 merged into main",
        ],
    },
    Rule {
        name: "player of a game or a community, told by a trade or a message",
        entity: "SYSTEM_USER",
        pattern: concat!(
            r"(?:Vendu à|Acheté à|Sold to|Bought from|Échange avec|Échange de|Trade with|Trade from|Coup de pouce à|You helped|Message envoyé à|Message sent to|Signalement ?:|défié par|battu par|invité par|offerts? par|challenged by|beaten by|invited by|offered by",
            r"|(?i:reply from|replies from|mentioned by|message from|dm from|whisper from|merged by|opened by|reported by|requested by|reviewed by|approved by|commented by|followed by|liked by|raid from|gift from)",
            r"|(?i:nouveau message de|message de|réponse de|mentionné par|nachricht von|antwort von|erwähnt von|nuevo mensaje de|mensaje de|respuesta de|mencionado por|nuovo messaggio da|messaggio da|risposta da|menzionato da|nieuw bericht van|bericht van|reactie van|genoemd door|nova mensagem de|mensagem de|resposta de))",
            r" (?P<v>[\p{L}\p{N}_][\p{L}\p{N}_.-]{1,28}[\p{L}\p{N}_])(?:$|[\s:,.;!?)])",
        ),
        check: is_player_handle,
        finds: &[
            ("Vendu à b4stien : Get Lucky", "b4stien"),
            ("Échange avec skrrt_jojo impossible", "skrrt_jojo"),
            ("Coup de pouce à P0pcornn : +50 notes", "P0pcornn"),
            (r#"Reply from QuietStorm_7 on "Raid""#, "QuietStorm_7"),
            ("Neue Nachricht von FrostByte9", "FrostByte9"),
            ("Nuevo mensaje de ElPibe_10", "ElPibe_10"),
            ("Merged by wrenOps into main", "wrenOps"),
        ],
        ignores: &[
            "Vendu à Lyon : 3 lots",
            "Échange avec Paul annulé",
            "Message from Thomas",
            "Reviewed by PROJ-1234",
        ],
    },
    Rule {
        name: "first player of a match and its score",
        entity: "SYSTEM_USER",
        pattern: r"(?m)^[ \t]*(?P<v>[\p{L}\p{N}][\p{L}\p{N}_.-]{1,28}[\p{L}\p{N}]) \d{1,2} - \d{1,2} [\p{L}\p{N}][\p{L}\p{N}_.-]{1,28}[\p{L}\p{N}][ \t]*$",
        check: is_player_handle,
        finds: &[("Kev_91 3 - 2 Zorglub", "Kev_91")],
        ignores: &["PSG 3 - 2 OM"],
    },
    Rule {
        name: "second player of a match and its score",
        entity: "SYSTEM_USER",
        pattern: r"(?m)^[ \t]*[\p{L}\p{N}][\p{L}\p{N}_.-]{1,28}[\p{L}\p{N}] \d{1,2} - \d{1,2} (?P<v>[\p{L}\p{N}][\p{L}\p{N}_.-]{1,28}[\p{L}\p{N}])[ \t]*$",
        check: is_player_handle,
        finds: &[("Zorglub 3 - 2 Kev_91", "Kev_91")],
        ignores: &["PSG 3 - 2 OM"],
    },
];

fn is_glued_name(m: &Match) -> bool {
    let value = m.value();
    let cut = value.find(['.', '_', '-']).or_else(|| {
        let mut capitals = value.char_indices().filter(|(_, c)| c.is_uppercase());
        capitals.nth(1).map(|(at, _)| at)
    });
    let Some((first, last)) = cut.map(|at| value.split_at(at)) else {
        return false;
    };
    let last = last.trim_start_matches(['.', '_', '-']).to_lowercase();
    let first = first.to_lowercase();
    let names = |given: &str, family: &str| {
        is_given(given) && (is_family(family) || value.contains('.') && family.len() >= 5)
    };
    let unknown = |word: &str| {
        word.chars().count() >= 4 && !is_in_dictionary(word) && !TECHNOLOGY.contains(&word)
    };
    m.is_whole()
        && unknown(&first)
        && unknown(&last)
        && (names(&first, &last) || names(&last, &first))
        && !m.after(2).starts_with(['(', ':'])
}

/// `claire-marchetti`, `cmarchetti`, `clairemarchetti2`.
fn has_full_name(account: &str) -> bool {
    let lower = account.to_lowercase();
    let parts: Vec<&str> = lower
        .split('-')
        .map(|part| part.trim_end_matches(|c: char| c.is_ascii_digit()))
        .filter(|part| !part.is_empty())
        .collect();
    let surname = |word: &str| word.len() >= 5 && is_family(word) && !is_in_dictionary(word);
    match parts[..] {
        [word] if word.is_ascii() => {
            word.len() >= 6 && surname(&word[1..])
                || (4..word.len().saturating_sub(4))
                    .any(|at| is_given(&word[..at]) && surname(&word[at..]))
        }
        [a, b] => {
            let unknown = |word: &str| word.len() >= 3 && !is_in_dictionary(word);
            (is_given(a) && (surname(b) || unknown(b)) || is_given(b) && surname(a))
                && !TECHNOLOGY.contains(&a)
                && !TECHNOLOGY.contains(&b)
        }
        _ => false,
    }
}

/// Whom a greeting addresses when it is nobody in particular.
#[rustfmt::skip]
const GREETED_GROUPS: &[&str] = &[
    "world", "team", "all", "everyone", "everybody", "folks", "friends", "friend", "guys", "colleagues", "colleague", "customer", "customers",
    "sir", "madam", "sirs", "there", "again", "user", "users", "reader", "readers", "support", "members", "neighbour", "neighbours", "candidate",
    "monsieur", "madame", "mesdames", "messieurs", "mademoiselle", "docteur", "maître", "tous", "toutes", "équipe", "client", "cliente", "clients",
    "collègue", "collègues", "voisin", "voisins", "voisine", "ami", "amis", "amie", "amies", "parents", "adhérent", "adhérents", "candidat", "candidate",
    "lecteur", "lecteurs", "professeur", "confrère", "confrères", "welt", "zusammen", "kollegen", "kolleginnen", "herr", "frau", "kunde", "kundin",
    "freunde", "mundo", "equipo", "todos", "todas", "señor", "señora", "cliente", "clientes", "amigo", "amiga", "amigos", "mondo", "tutti", "signore",
    "signora", "iedereen", "collega", "heer", "mevrouw", "dad", "mom", "mum", "papa", "maman", "assistant", "claude", "chatgpt", "siri", "alexa",
];

fn is_personal_account(m: &Match) -> bool {
    /// Placeholders and accounts created by well-known images.
    const COMMON: &[&str] = &[
        "Public",
        "Shared",
        "Default",
        "All",
        "defaultuser0",
        "crontabs",
        "yourname",
        "you",
        "linuxbrew",
        "coder",
        "vscode",
    ];
    let name = m.value().trim_end_matches(['.', '-']);
    name.len() >= 2
        && name.contains(char::is_alphabetic)
        && !is_shared_account(name)
        && !COMMON
            .iter()
            .any(|common| common.eq_ignore_ascii_case(name))
}

/// `xKrovex92`, `Lou_Bitz`, `DjMarvoz`: a name made up for a game or a forum.
/// Digits among letters, an underscore, or a capital inside the word tell it
/// from the words and the names of a language, a single word from a person.
fn is_player_handle(m: &Match) -> bool {
    is_coined_handle(m.value())
}

/// Whether `name` is made up: digits among letters, an underscore, or a
/// capital inside the word. Not a ticket (`PROJ-1234`), a word or a known name.
pub(crate) fn is_coined_handle(name: &str) -> bool {
    let ticket = name.split_once('-').is_some_and(|(key, number)| {
        key.chars().all(|c| c.is_ascii_uppercase()) && number.chars().all(|c| c.is_ascii_digit())
    });
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    let digits = name.chars().any(|c| c.is_ascii_digit());
    let inner_capital = name
        .chars()
        .zip(name.chars().skip(1))
        .any(|(a, b)| a.is_lowercase() && b.is_uppercase());
    let lower = name.to_lowercase();
    letters >= 2
        && !ticket
        && (digits || name.contains('_') || inner_capital)
        && !is_in_dictionary(&lower)
        && !crate::technical::is_known(&lower)
        && !crate::lexicon::is_public_name(&lower)
        && !crate::lexicon::is_public_person(name)
        && !is_shared_account(name)
}
