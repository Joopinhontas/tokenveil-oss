//! Postal codes and addresses outside France.
//!
//! Formats: Universal Postal Union addressing sheets
//! (<https://www.upu.int/en/postal-solutions/programmes-services/addressing-solutions>).

use crate::rule::{any, whole, Match, Rule};

const LOCATION: &str = "LOCATION";

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "Canadian postal code",
        entity: LOCATION,
        pattern: r"(?-u:\b)[ABCEGHJ-NPRSTVXY]\d[ABCEGHJ-NPRSTV-Z][ -]?\d[ABCEGHJ-NPRSTV-Z]\d(?-u:\b)",
        check: |m| {
            let spaced = m.value().len() == 7;
            m.is_whole()
                && (spaced
                    || m.preceded_by(
                        24,
                        &[
                            "qc",
                            "on",
                            "bc",
                            "ab",
                            "mb",
                            "sk",
                            "ns",
                            "nb",
                            "nl",
                            "pe",
                            "yt",
                            "québec",
                            "quebec",
                            "ontario",
                            "montréal",
                            "montreal",
                            "toronto",
                            "ottawa",
                            "vancouver",
                            "calgary",
                            "postal",
                            "code postal",
                            "canada",
                        ],
                    ))
        },
        finds: &[
            ("Montréal H2X 3J6", "H2X 3J6"),
            ("Toronto, ON M5V3L9", "M5V3L9"),
        ],
        ignores: &["hash H2X3J6", "H2X 3J", "D2X 3J6"],
    },
    Rule {
        name: "Irish Eircode",
        entity: LOCATION,
        pattern: r"(?-u:\b)(?:[AC-FHKNPRTV-Y]\d{2}|D6W) ?[0-9AC-FHKNPRTV-Y]{4}(?-u:\b)",
        check: |m| {
            let (route, rest) = (&m.value()[..3], m.value()[3..].trim_start());
            let spaced = m.value().contains(' ');
            let mixed = rest.contains(|c: char| c.is_ascii_digit())
                && rest.contains(|c: char| c.is_ascii_uppercase());
            let named = m.preceded_by(
                32,
                &[
                    "eircode", "dublin", "cork", "galway", "limerick", "ireland", "irlande", "co",
                ],
            );
            m.is_whole() && (named || spaced && mixed && !route.ends_with("00"))
        },
        finds: &[
            ("Dublin 2, D02 X285", "D02 X285"),
            ("Eircode A65F4E2", "A65F4E2"),
            ("at T12 K8AF today", "T12 K8AF"),
        ],
        ignores: &["H26 4K60FPSS", "A10 2048", "F16 FROM"],
    },
    Rule {
        name: "postcode without its space",
        entity: LOCATION,
        pattern: r"(?i)(?-u:\b)(?:post ?code|postal code|code postal|zip(?: ?code)?|pin(?: ?code)?|eircode|postleitzahl|plz|npa)(?:\s*(?:is|est|:|=))*\s*(?P<v>[A-Z]{1,2}\d[A-Z\d]? ?\d[A-Z]{2}|\d{5}(?:-\d{4})?|\d{3} ?\d{3}|\d{4}(?: ?[A-Z]{2})?)(?-u:\b)",
        check: any,
        finds: &[
            ("postcode nw16xe", "nw16xe"),
            ("ZIP 94103", "94103"),
            ("PIN code 560 001", "560 001"),
            ("NPA 1201", "1201"),
        ],
        ignores: &["postcode required", "zip 12 files"],
    },
    Rule {
        name: "postal code with its country letter",
        entity: LOCATION,
        pattern: r"(?-u:\b)(?:B|L|CH|LU|BE|A|D|MC)-\d{4,5} \p{Lu}[\p{L}'-]+(?:[ -]\p{Lu}[\p{L}'-]+){0,3}",
        check: whole,
        finds: &[
            ("siège : L-2449 Luxembourg", "L-2449 Luxembourg"),
            ("B-1000 Bruxelles", "B-1000 Bruxelles"),
            ("CH-1201 Genève", "CH-1201 Genève"),
        ],
        ignores: &["B-1000 units"],
    },
    Rule {
        name: "postal code of four digits before its city",
        entity: LOCATION,
        pattern: r"(?-u:\b)[1-9]\d{3} \p{Lu}[\p{L}'-]+(?:[ -]\p{Lu}[\p{L}'-]+){0,3}",
        check: |m| {
            let city = m.value()[5..].to_lowercase();
            let first = city.split([' ', '-']).next().unwrap_or_default();
            m.is_whole()
                && (after_street(m)
                    || (CITIES_4.contains(&first) || CITIES_4.contains(&city.as_str()))
                        && !m.value().starts_with("20")
                        && !m.value().starts_with("19"))
        },
        finds: &[
            ("Rue de la Loi 16, 1000 Bruxelles", "1000 Bruxelles"),
            ("à 4000 Liège", "4000 Liège"),
            ("Rue du Moulin 3, 2034 Peseux", "2034 Peseux"),
            ("domicilié 1204 Genève", "1204 Genève"),
        ],
        ignores: &[
            "in 2024 Budget rose",
            "2024 Paris",
            "1000 Users",
            "1500 Bytes",
        ],
    },
    Rule {
        name: "city before its postal code",
        entity: LOCATION,
        pattern: concat!(
            r"(?-u:\b)(?:\p{Lu}[\p{L}'-]+ ){0,2}\p{Lu}[\p{L}'-]+,? (?:NSW|VIC|QLD|SA|WA|TAS|NT|ACT),? \d{4}(?-u:\b)",
            r"|(?-u:\b)(?:New Delhi|Delhi|Mumbai|Bombay|Bangalore|Bengaluru|Chennai|Hyderabad|Kolkata|Pune|Ahmedabad|Jaipur|Lucknow|Surat|Nagpur|Indore|Bhopal|Kochi|Gurgaon|Gurugram|Noida|Chandigarh|Coimbatore|Karnataka|Maharashtra|Tamil Nadu|Kerala|Gujarat|Haryana|Telangana|Punjab|Uttar Pradesh|West Bengal|India),?(?: ?-)? ?[1-8]\d{2} ?\d{3}(?-u:\b)",
            r"|(?-u:\b)(?:Auckland|Wellington|Christchurch|Hamilton|Dunedin|Tauranga|Johannesburg|Sandton|Cape Town|Durban|Pretoria|Bloemfontein|Centurion),? \d{4}(?-u:\b)",
            r"|(?-u:\b)(?:Singapore|Singapour) \d{6}(?-u:\b)",
        ),
        check: |m| {
            // "Auckland 2024" is more often an event than an address.
            let digits = m.value().bytes().filter(u8::is_ascii_digit).count();
            let code = &m.value()[m.value().len() - 4..];
            let year = digits == 4 && (code.starts_with("20") || code.starts_with("19"));
            m.is_whole() && (!year || m.value().contains([',']) || m.value().contains("NSW"))
        },
        finds: &[
            ("lives in Surry Hills NSW 2010", "Surry Hills NSW 2010"),
            ("Bengaluru 560001, India", "Bengaluru 560001"),
            ("Jaipur - 302015", "Jaipur - 302015"),
            ("New Delhi - 110 001", "New Delhi - 110 001"),
            ("Auckland 1010", "Auckland 1010"),
            ("Singapore 238823", "Singapore 238823"),
        ],
        ignores: &["Auckland 2024", "Version SA 12"],
    },
    Rule {
        name: "American state in full and zip code",
        entity: LOCATION,
        pattern: r"(?-u:\b)(?:\p{Lu}[\p{L}'-]+ ){0,2}\p{Lu}[\p{L}'-]+, (?:Alabama|Alaska|Arizona|Arkansas|California|Colorado|Connecticut|Delaware|Florida|Georgia|Hawaii|Idaho|Illinois|Indiana|Iowa|Kansas|Kentucky|Louisiana|Maine|Maryland|Massachusetts|Michigan|Minnesota|Mississippi|Missouri|Montana|Nebraska|Nevada|New Hampshire|New Jersey|New Mexico|New York|North Carolina|North Dakota|Ohio|Oklahoma|Oregon|Pennsylvania|Rhode Island|South Carolina|South Dakota|Tennessee|Texas|Utah|Vermont|Virginia|Washington|West Virginia|Wisconsin|Wyoming|[A-Z]{2}),? \d{5}(?:-\d{4})?(?-u:\b)",
        check: |m| !m.value().contains("HTTP"),
        finds: &[("in Austin, Texas 78701", "Austin, Texas 78701")],
        ignores: &["Austin, Texas"],
    },
    Rule {
        name: "postal code after a street, in lowercase",
        entity: LOCATION,
        pattern: r"(?i)(?-u:\b)(?:rue|avenue|av|bd|boulevard|chemin|impasse|all[ée]e|route|quai|place|cours|r[ée]sidence|lotissement|lieu-dit|street|road|lane|stra(?:ss|ß)e|calle|via)(?-u:\b)[^\n\d]{2,50}?[ ,]+(?P<v>\d{5} \p{L}[\p{L}'-]+(?:[ -]\p{L}[\p{L}'-]+){0,2}?)(?:[\s,.;)]|$)",
        check: whole,
        finds: &[
            ("31 rue des tanneurs, 91822 belfort", "91822 belfort"),
            (
                "8 rue des lilas, 44800 saint-herblain",
                "44800 saint-herblain",
            ),
        ],
        ignores: &["route de 12 km", "place 12345"],
    },
    Rule {
        name: "street with its number at the end",
        entity: LOCATION,
        pattern: concat!(
            r"(?-u:\b)(?:[Rr]ue|[Aa]venue|[Aa]v\.|[Bb]oulevard|[Bb]d\.?|[Cc]haussée|[Pp]lace|[Cc]hemin|[Cc]h\.|[Rr]oute|[Qq]uai|[Dd]rève|[Cc]los|[Ss]quare|[Aa]llée|[Ii]mpasse|[Ss]entier|[Mm]ontée|[Cc]ôte|[Vv]al)",
            r"(?: (?:de|du|des|la|le|les|en|sur|aux|à|et)| (?:de l'|d'|l'|de la |du |des )?\p{Lu}[\p{L}'.-]+| [dl]'\p{Lu}[\p{L}'.-]+){1,7},? \d{1,4} ?[a-zA-Z]?(?-u:\b)(?:,? ?(?:bte|boîte|bus|box) ?[\dA-Z]{1,4}(?-u:\b))?",
        ),
        check: |m| {
            // "Rue Haute 12 personnes": the letter is the start of nothing.
            m.value().matches(char::is_uppercase).count() > 0 && m.is_whole()
        },
        finds: &[
            (
                "habite Rue de la Loi 16, 1000 Bruxelles",
                "Rue de la Loi 16",
            ),
            ("Avenue Louise 143 bte 5", "Avenue Louise 143 bte 5"),
            ("Chaussée de Wavre 1234", "Chaussée de Wavre 1234"),
            ("rue du Rhône 14", "rue du Rhône 14"),
            (
                "boulevard Grande-Duchesse Charlotte 62",
                "boulevard Grande-Duchesse Charlotte 62",
            ),
        ],
        ignores: &["en place de 12", "place 12", "route de 3 km"],
    },
    Rule {
        name: "Indian address",
        entity: LOCATION,
        pattern: r"(?-u:\b)(?:(?:Flat|Plot|House|Shop|Door|Villa)(?: No\.?)?|H\.? ?No\.?|#) ?\d[\w/-]{0,7},? (?:[\p{Lu}\d][\w'.-]*,? ){1,8}(?:Road|Rd|Nagar|Marg|Colony|Layout|Enclave|Vihar|Street|Society|Apartments?|Cross|Main|Block|Phase|Sector \d{1,3}|Salai|Chowk)(?-u:\b)",
        check: any,
        finds: &[(
            "at Flat 302, Sai Residency, 14th Cross, Indiranagar Layout today",
            "Flat 302, Sai Residency, 14th Cross, Indiranagar Layout",
        )],
        ignores: &["House 12 was sold", "Plot 3 shows the Phase"],
    },
    Rule {
        name: "Singapore address",
        entity: LOCATION,
        pattern: r"(?-u:\b)(?:Blk|Block) \d{1,4}[A-Z]?(?: \p{Lu}[\p{L}'-]+){1,5}(?: \d{1,3})?(?:,? #\d{2}-\d{2,4})?(?-u:\b)|#\d{2}-\d{2,4}(?-u:\b)|(?-u:\b)S ?\(\d{6}\)",
        check: any,
        finds: &[
            (
                "at Blk 123 Ang Mo Kio Ave 3 #05-12 now",
                "Blk 123 Ang Mo Kio Ave 3 #05-12",
            ),
            ("Jurong S(560123)", "S(560123)"),
        ],
        ignores: &["Block 12 of 40", "issue #05"],
    },
    Rule {
        name: "flat and building",
        entity: LOCATION,
        pattern: r"(?-u:\b)(?:Flat|Apartment|Apt\.?|Unit|Suite) \d{1,4}[A-Z]?, \d{1,4}[A-Z]?(?: \p{Lu}[\p{L}'-]+){1,4}",
        check: any,
        finds: &[("to Flat 3, 12 Elm Grove please", "Flat 3, 12 Elm Grove")],
        ignores: &["Unit 3, 12 tests"],
    },
    Rule {
        name: "post office box",
        entity: LOCATION,
        pattern: r"(?-u:\b)(?:\d{2} )?(?:B\.?P\.?|P\.? ?O\.? ?Box|Postbus|Case postale|C\.P\.|Private Bag|GPO Box) ?(?:X ?)?\d{1,6}(?:,? \p{Lu}[\p{L}'-]+(?:-\p{Lu}[\p{L}'-]+)?(?: \d{2}(?-u:\b))?)?",
        check: |m| m.is_whole() && !m.after(1).starts_with('/'),
        finds: &[
            ("écrire à BP 1234 Dakar", "BP 1234 Dakar"),
            ("01 BP 4567 Abidjan 01", "01 BP 4567 Abidjan 01"),
            ("PO Box 789, Nairobi", "PO Box 789, Nairobi"),
            ("Case postale 12", "Case postale 12"),
        ],
        ignores: &["BP 12/8", "BP stable"],
    },
];

/// Cities of Belgium, Luxembourg, Switzerland and Tunisia, where the postal
/// code looks like any number of four digits.
const CITIES_4: &[&str] = &[
    "bruxelles",
    "brussel",
    "brussels",
    "anvers",
    "antwerpen",
    "gand",
    "gent",
    "charleroi",
    "liège",
    "liege",
    "bruges",
    "brugge",
    "namur",
    "louvain",
    "leuven",
    "mons",
    "ixelles",
    "schaerbeek",
    "anderlecht",
    "uccle",
    "etterbeek",
    "wavre",
    "nivelles",
    "tournai",
    "verviers",
    "ostende",
    "oostende",
    "hasselt",
    "kortrijk",
    "courtrai",
    "mechelen",
    "malines",
    "arlon",
    "luxembourg",
    "luxemburg",
    "esch",
    "differdange",
    "dudelange",
    "zurich",
    "zürich",
    "genève",
    "geneve",
    "geneva",
    "bâle",
    "basel",
    "lausanne",
    "berne",
    "bern",
    "winterthur",
    "lucerne",
    "luzern",
    "lugano",
    "fribourg",
    "neuchâtel",
    "sion",
    "montreux",
    "vevey",
    "nyon",
    "carouge",
    "yverdon",
    "tunis",
    "sfax",
    "sousse",
];

/// Right after a street and its number: `Rue de la Loi 16, `.
fn after_street(m: &Match) -> bool {
    let before = m.before(70).trim_end_matches([' ', ',', '\n', '\r']);
    let line = before.rsplit(['.', ';']).next().unwrap_or_default();
    let numbered = line
        .rsplit(' ')
        .next()
        .is_some_and(|word| word.starts_with(|c: char| c.is_ascii_digit()) && word.len() <= 5);
    let lower = line.to_lowercase();
    let street = [
        "rue ",
        "avenue ",
        "boulevard ",
        "chaussée ",
        "place ",
        "chemin ",
        "route ",
        "quai ",
        "allée ",
        "clos ",
        "square ",
        "impasse ",
        "straat",
        "laan",
        "strasse",
        "straße",
        "weg ",
        "gasse ",
        "platz ",
        "plein ",
        "via ",
    ];
    numbered && street.iter().any(|word| lower.contains(word))
}
