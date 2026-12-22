//! Values announced by a word close to them, without the punctuation of a
//! field: "born on", "my number", "carte d'identité".

use crate::dialogue::COUNTED;
use crate::generic::is_title;
use crate::keys::{is_common_word, is_shared_account};
use crate::plausible::{is_reference, looks_like_password};
use crate::rule::{any, Match, Rule};

fn has_digits(m: &Match, least: usize) -> bool {
    m.value().bytes().filter(u8::is_ascii_digit).count() >= least
}

fn is_person(m: &Match) -> bool {
    let value = m.value().to_lowercase();
    !is_shared_account(&value)
        && !is_common_word(&value)
        && !matches!(
            value.as_str(),
            "has"
                | "with"
                | "and"
                | "info"
                | "warn"
                | "warning"
                | "error"
                | "debug"
                | "trace"
                | "fatal"
                | "notice"
                | "note"
                | "todo"
                | "kernel"
                | "total"
        )
}

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "date after a word about birth",
        entity: "DATE_OF_BIRTH",
        pattern: concat!(
            r"(?i)(?-u:\b)(?:n[ée]e?s?|born|b\.|geb\.?|geboren|anniversaire|birthday|bday|birthdate|dob|ddn|nat[oa] il|nacid[oa]|naissance|geburtsdatum|geboortedatum|urodzon[ya])",
            r"(?-u:\b|[ :])[^\d\n]{0,30}?(?P<v>\d{4}[-/. ]?\d{2}[-/. ]?\d{2}|\d{1,2}[-/. ]\d{1,2}[-/. ]\d{2,4}|\d{1,2}(?:er|st|nd|rd|th|\.)? (?:de )?\p{L}{3,10}\.?,? (?:de )?\d{4}|(?:january|february|march|april|may|june|july|august|september|october|november|december) \d{1,2}(?:st|nd|rd|th)?,? \d{4})(?-u:\b)",
        ),
        check: any,
        finds: &[
            ("elle est née un 20 février 1983, donc", "20 février 1983"),
            ("geb. am 21.01.1955 in Ulm", "21.01.1955"),
            ("X (b. 5 August 1961) was", "5 August 1961"),
            ("BDAY:19521113", "19521113"),
            ("anniversaire de Zoe : 25.07.1949", "25.07.1949"),
        ],
        ignores: &["released on 12/05/2023", "the job born again in 2024"],
    },
    Rule {
        name: "number after a word about phones",
        entity: "PHONE_NUMBER",
        pattern: r"(?i)(?:(?-u:\b)(?:num[ée]ro|num|t[ée]l[ée]fono?|telefon|telefoon|telefone|t[ée]l[ée]phone|t[ée]l|phone|mobile|m[oó]vil|handy|gsm|portable|cell|fax|call me|text me|appelle[rz]?(?:-moi)?|joignable)(?-u:\b)(?: (?:au|at|on|is|est|sur|le))?[ .:]{0,4}|wa\.me/)(?P<v>\+?\(?\d[\d .()/-]{6,18}\d)(?-u:\b)",
        check: |m| has_digits(m, 8) && !m.value().contains("  "),
        finds: &[
            ("mon num : 0674 893 652, dispo", "0674 893 652"),
            ("wa.me/33640112965 or", "33640112965"),
            ("Teléfono: 612 320 341", "612 320 341"),
            ("call me at 415 555 0132 later", "415 555 0132"),
        ],
        ignores: &["num 12", "phone 12 pro"],
    },
    Rule {
        name: "phone number alone on its line",
        entity: "PHONE_NUMBER",
        pattern: r"(?m)^[ \t]*(?P<v>(?:\+\d{1,3} ?)?\(?0\d{1,3}\)?[-/ ]\d{2,4}(?:[- ]\d{2,4}){1,4})[ \t]*$",
        check: |m| (8..=14).contains(&m.value().bytes().filter(u8::is_ascii_digit).count()),
        finds: &[("Anna\n070-070 38 91", "070-070 38 91")],
        ignores: &["2024-05-02", "10 20 30 40"],
    },
    Rule {
        name: "number after the name of an identity document",
        entity: "NATIONAL_ID",
        pattern: r"(?i)(?-u:\b)(?:s[ée]cu|s[ée]curit[ée] sociale|nir|bsn|burgerservicenummer|carte d'identit[ée]|passe?port|reisepass|personalausweis|permis(?: de conduire)?|cni|mrn|dni|nie|cpf|pesel|codice fiscale|personnummer|steuer-?id|ssn|nhs)(?: (?:n°|no|number|num[ée]ro|nr|is|est))*\.?[ :#]{0,3}(?P<v>[A-Z0-9]*\d[A-Z0-9]*(?:[ .-][A-Z0-9]*\d[A-Z0-9]*){0,8})(?-u:\b)",
        check: |m| {
            has_digits(m, 5)
                || m.value().len() >= 8
                    && has_digits(m, 2)
                    && !m.value().contains(|c: char| c == ' ' || c.is_lowercase())
        },
        finds: &[
            ("sécu 2580447878539", "2580447878539"),
            ("burgerservicenummer 293715610", "293715610"),
            ("carte d'identité XW0OIL1VH, copies", "XW0OIL1VH"),
            ("MRN 31031727, BP", "31031727"),
        ],
        ignores: &["passport control", "ssn column"],
    },
    Rule {
        name: "wallet address",
        entity: "BANK_ACCOUNT",
        pattern: r"(?-u:\b)(?P<v>bc1[a-z0-9]{25,60}|[13][1-9A-HJ-NP-Za-km-z]{33})(?-u:\b)",
        check: |m| has_digits(m, 4) && m.value().bytes().any(|b| b.is_ascii_lowercase()),
        finds: &[(
            "wallet bc1qw354x9nghxs3my8fvuh8dw5n7mx8fywm75f2ck,",
            "bc1qw354x9nghxs3my8fvuh8dw5n7mx8fywm75f2ck",
        )],
        ignores: &["1234567890123456789012345678901234"],
    },
    Rule {
        name: "code given in an answer",
        entity: "PASSWORD",
        pattern: r"(?i)(?-u:\b)(?:\w+ )?(?:code|codice|c[oó]digo)(?-u:\b)[^\n:\d]{0,40}(?:[:?]|c'est|è|é|(?-u:\b)(?:is|est|was|said|say|dit|r[ée]pondu|gave|donn[ée]))[ \t]*(?:\n[^\n:]{1,20}:[ \t]*)?(?P<v>\d{4,8})(?-u:\b)",
        check: |m| {
            let intro = m.before(60).to_lowercase();
            let start = intro.rfind("code").unwrap_or(0);
            let next = m.after(16).trim_start().to_lowercase();
            let next = next.split(|c: char| !c.is_alphabetic()).next();
            if next.is_some_and(|word| COUNTED.contains(&word)) {
                return false;
            }
            ![
                "error ",
                "status ",
                "exit ",
                "response ",
                "country ",
                "return ",
                "erreur ",
                "product ",
            ]
            .iter()
            .any(|word| intro[..start].ends_with(word))
        },
        finds: &[
            ("the code for the door: 400539", "400539"),
            ("what's the code?\nA: 832100", "832100"),
        ],
        ignores: &[
            "the code is 4500 lines long",
            "error code: 5021",
            "exit code 1370",
        ],
    },
    Rule {
        name: "author of a chat message",
        entity: "PERSON",
        pattern: r"(?m)^(?:\[\d{1,2}[:h]\d{2}(?::\d{2})?(?: ?[AP]M)?\]|\(\d{1,2}:\d{2}\)|\d{1,2}:\d{2}(?::\d{2})?)[ \t]+<?(?P<v>\p{L}[\p{L}\p{N}._-]{2,30}(?: \p{Lu}[\p{L}-]+)?)>?(?:: |[ \t]*$)|^<(?P<a>\w[\w.-]{2,})> ",
        check: |m| is_person(m) && !is_title(m.value(), ""),
        finds: &[
            ("[09:41] parisa: le build", "parisa"),
            ("<xX_ktl_Xx> anyone", "xX_ktl_Xx"),
        ],
        ignores: &[
            "[09:41] error: le build",
            "09:41 server: up",
            "9:00 Welcome Coffee",
        ],
    },
    Rule {
        name: "account of a connection string",
        entity: "SYSTEM_USER",
        pattern: r"(?i)(?-u:\b)(?:user id|uid|user(?:name)?|login)[ \t]*=[ \t]*(?P<v>[a-z][a-z0-9._-]{2,40});",
        check: is_person,
        finds: &[("User Id=jdupont;Pwd=x;", "jdupont")],
        ignores: &["user=root;", "uid=sa;"],
    },
    Rule {
        name: "password of a connection string",
        entity: "PASSWORD",
        pattern: r#"(?i)(?-u:\b)(?:pwd|password)[ \t]*=[ \t]*(?P<v>[^;\s"'{$<]{5,});"#,
        check: |m| looks_like_password(m.value()) && !is_reference(m.value()),
        finds: &[("User Id=x;Pwd=hcfkrck354;", "hcfkrck354")],
        ignores: &["password=getpass();", "pwd=${DB_PWD};"],
    },
    Rule {
        name: "account on the line of its password",
        entity: "SYSTEM_USER",
        pattern: r#"(?i)(?:^|\s)(?:-u|--user(?:name)?|\w*user(?:name)?)[ =]["']?(?P<v>[a-z][a-z0-9._-]{2,40})["']?\s+(?:-p|--pass|\w*pass|secret)"#,
        check: is_person,
        finds: &[
            ("docker login -u ohoffmann -p x", "ohoffmann"),
            ("export PGUSER=joyelaran PGPASSWORD=x", "joyelaran"),
            ("vpdn username fvandenberghe password 0 x", "fvandenberghe"),
        ],
        ignores: &["mysql -u root -p", "the user has password"],
    },
    Rule {
        name: "account given to a database client",
        entity: "SYSTEM_USER",
        pattern: r"(?-u:\b)(?:psql|pg_dump|pg_restore|pg_basebackup|mysql|mysqldump|mysqladmin|mariadb|mariadb-dump|mongosh?|mongodump|clickhouse-client|sqlcmd|cqlsh)(?-u:\b)[^\n|;&]*?[ \t](?:-[uU]|--user(?:name)?)[ \t]*=?[ \t]*(?P<v>[a-z][a-z0-9._-]{1,40})(?:\s|$)",
        check: is_person,
        finds: &[("psql -h db-prod.vauban.example -U crm", "crm")],
        ignores: &["psql -U postgres", "mysql -u root -p"],
    },
    Rule {
        name: "account above its password",
        entity: "SYSTEM_USER",
        pattern: r#"(?im)^[ \t-]*(?:name|compte|edit|login|user|konto|account|identifiant|benutzer|usuario|utente)[ \t]*[:=]?[ \t]*["']?(?P<v>[a-z][a-z0-9._-]{2,40})["']?[ \t]*\r?\n[ \t]*(?:set |- )?["']?(?:pass|mot.?de.?passe|pwd|mdp|contrase|kennwort|user:)"#,
        check: is_person,
        finds: &[
            ("  compte: snopykn\n  motdepasse: 'x'", "snopykn"),
            ("edit \"clhqulp\"\n  set passwd ENC x", "clhqulp"),
        ],
        ignores: &["name: api\npassword: x", "login: admin\npassword: x"],
    },
    Rule {
        name: "account given to a command",
        entity: "SYSTEM_USER",
        pattern: r#"(?i)(?-u:\b)(?:htpasswd (?:-\w+ )*\S+|net user|useradd(?: -\w+)*|adduser|New-LocalUser(?: -Name)?|secret add name=|user add name=|Author:|Committer:|Assignee:)[ \t]*["']?(?P<v>[a-z][a-z0-9._-]{2,40})(?:["' <]|$)"#,
        check: is_person,
        finds: &[
            ("htpasswd -bc .htpasswd seatpnm X", "seatpnm"),
            ("New-LocalUser \"cynbvvs\" -P", "cynbvvs"),
        ],
        ignores: &["adduser deploy "],
    },
    Rule {
        name: "first name in lowercase",
        entity: "PERSON",
        pattern: GIVEN_NAMES,
        check: |m| {
            !m.before(4)
                .ends_with(['/', '.', '_', '-', '@', '=', '"', '\''])
                && !m.after(4).starts_with(['/', '_', '(', '=', '@'])
                && (!m.after(4).starts_with('.') || m.after(4)[1..].starts_with([' ', '\n']))
        },
        finds: &[
            ("celui de guillemette aussi", "guillemette"),
            ("hey its karim from accounting", "karim"),
        ],
        ignores: &["/home/karim/x", "martin.example", "the build is red"],
    },
];

/// Frequent first names in France and its neighbours that are no ordinary
/// word in French or English. The models need capitals to see them.
pub(crate) const GIVEN_NAMES: &str = concat!(
    r"(?-u:\b)(?P<v>adele|adrien|agathe|agnes|ahmed|alessandro|alexandra|alexandre|alexis|alice|aline|amandine|amelie|amina|anais|anders|andreas|andrea|aniela|anna|anne|antoine|antonio|arnaud|arthur|astrid|audrey|aurelie|aurelien",
    r"|baptiste|barbara|bastien|beatrice|benjamin|benoit|bernard|bertrand|brigitte|camille|carlos|carmen|caroline|catherine|cecile|cedric|celine|charlotte|christelle|christian|christine|christophe|claire|claudia|claudine|clement|corentin|cyril",
    r"|damien|daniel|daniele|david|deborah|delphine|denis|diego|dimitri|dominique|dorothee|edouard|elena|eleonore|elisabeth|elizabeth|elodie|emilie|emma|emmanuel|enzo|eric|erik|esperanza|estelle|etienne|eva|fabien|fabrice|farid|fatima|fatou|felix|fernando|florence|florent|florian|francesca|francis|franck|francois|francoise|frederic|frederique",
    r"|gabriel|gabrielle|gaelle|gautier|genevieve|geoffrey|georges|gerard|ghislaine|gilles|giovanni|giulia|gregory|guillaume|guillemette|gustav|gwenaelle|hans|hassan|helene|henri|herve|hugo|ibrahim|ines|ingrid|isabelle|ivan|jacqueline|jacques|javier|jean|jennifer|jeremie|jeremy|jerome|jessica|joao|jonathan|jorge|jose|josephine|juan|julien|julie|juliette|justine|karim|karine|katarzyna|kenji|kevin|khadija",
    r"|laetitia|laura|laurence|laurent|lea|leila|leonardo|lionel|lorenzo|louis|louise|luca|lucas|lucia|lucie|lucien|ludovic|magali|mamadou|manon|manuel|marc|marcel|marco|margaux|maria|marianne|marie|marion|marta|martine|mateusz|mathias|mathieu|mathilde|matteo|matthias|matthieu|maxime|mehdi|melanie|michel|michele|miguel|mireille|mohamed|mohammed|monique|morgane|mustapha",
    r"|nadia|nadine|natacha|nathalie|nathan|nicolas|nicole|noemie|nora|oksana|olivier|pablo|paola|pascal|patrice|patricia|patrick|paul|pauline|pedro|philippe|quentin|rachid|raphael|raymond|regis|remi|renaud|rene|ricardo|richard|robert|roberto|romain|sabine|samira|samuel|sandrine|sebastian|sebastien|sergio|simone|sofia|solange|solene|solveig|sophie|stefan|stefano|stephane|stephanie|suzanne|sven|sylvain|sylvie",
    r"|tatiana|theo|theresa|therese|thibault|thierry|thomas|tomasz|valentin|valerie|vanessa|veronique|vincent|virginie|vladimir|wilhelmina|william|xavier|yann|yannick|yasmine|youssef|yves|yvette|yvonne|zoe|parisa)(?-u:\b)",
);
