//! What only the English of offices and of the United States writes: companies
//! named after their trade, policies, plates and accounts behind their label,
//! streets in lowercase.

use crate::lexicon::{is_family, is_given};
use crate::rule::{Match, Rule};
use crate::words::is_in_dictionary;

/// Trades that end the name of a company, and seldom a title.
macro_rules! trades {
    () => {
        r"(?:Roofing|ROOFING|HVAC|Heating|HEATING|Plumbing|PLUMBING|Pools|POOLS|Towing|TOWING|Dental|DENTAL|Dentistry|Orthodontics|ORTHODONTICS|Janitorial(?: Services)?|JANITORIAL(?: SERVICES)?|Landscaping|LANDSCAPING|Lawn Care|LAWN CARE|Realty|REALTY|Realtors|Real Estate|REAL ESTATE|Title|TITLE|Escrow|Lumber|LUMBER|Paving|PAVING|Trucking|TRUCKING|Welding|WELDING|Marina|MARINA|Motors|MOTORS|Bakery|BAKERY|Brewing|BREWING|Brewery|Florist|FLORIST|Flowers|Pharmacy|PHARMACY|Veterinary(?: Clinic| Hospital)?|VETERINARY(?: CLINIC)?|Animal Hospital|ANIMAL HOSPITAL|Pediatrics|PEDIATRICS|Dermatology|Cardiology|Orthopedics|ORTHOPEDICS|Chiropractic|CHIROPRACTIC|Credit Union|CREDIT UNION|Savings Bank|Bank|BANK|Bancorp|Storage|STORAGE|Fabrication|FABRICATION|Electric|ELECTRIC|Excavating|EXCAVATING|Pest Control|PEST CONTROL|Auto Body|AUTO BODY|Auto Repair|AUTO REPAIR|Tire|TIRE|Drywall|Masonry|MASONRY|Concrete|CONCRETE|Flooring|FLOORING|Cabinets|Seafood|SEAFOOD|Vineyards|Winery|Salon|SALON|Boutique|BOUTIQUE|Fitness|Daycare|DAYCARE|Preschool|Academy|ACADEMY|Funeral Home|FUNERAL HOME|Nursing Home|Senior Living|Apartments|APARTMENTS|Condominiums|Estates|HOA|Homeowners Association|Country Club|Golf Club|Yacht Club|Medical Center|MEDICAL CENTER|Surgery Center|Urgent Care|Supply(?: Co(?:mpany|\.)?)?|SUPPLY(?: CO(?:MPANY|\.)?)?|Feed(?: & Seed| and Seed)?|Grocery|GROCERY|Market|MARKET|Diner|Grill|GRILL|Pizzeria|Steakhouse|Hardware|HARDWARE|Outfitters|Freight|FREIGHT|Logistics|LOGISTICS|Energy|Oilfield(?: Services)?|Ranch|Farms|FARMS|Orchards|Law Firm|Law Group|Law Office|Attorneys|CPAs?|Insurance(?: Agency| Group)?|INSURANCE(?: AGENCY)?|Staffing|STAFFING|Partners|Holdings|HOLDINGS|Capital|Ventures|Properties|PROPERTIES|Construction|CONSTRUCTION|Builders|BUILDERS|Contractors|Contracting|Engineering|Foods|FOODS|Catering|CATERING|Cleaners|CLEANERS|Church|CHURCH|Elementary(?: School)?|ELEMENTARY(?: SCHOOL)?|Middle School|High School|HIGH SCHOOL|High|ISD|PTA|PTO|Little League)"
    };
}

/// Words before a trade that make a kind of company, or a department, of it.
#[rustfmt::skip]
const KINDS: &[&str] = &[
    "the", "a", "an", "our", "your", "my", "his", "her", "their", "this", "that", "these", "any", "every", "each", "all", "some", "no", "new", "old", "local", "best", "top", "good", "free",
    "cheap", "general", "commercial", "residential", "industrial", "professional", "emergency", "annual", "monthly", "weekly", "daily", "public", "private", "public", "state", "federal",
    "national", "regional", "county", "city", "community", "family", "central", "main", "small", "big", "large", "open", "closed", "full", "part", "senior", "junior", "head", "chief", "lead",
    "information", "data", "cloud", "network", "computer", "software", "customer", "client", "health", "home", "car", "auto", "life", "travel", "pet", "dental", "medical", "vision", "renters",
    "homeowners", "liability", "business", "job", "real", "property", "estate", "account", "food", "farm", "stock", "flea", "job", "labor", "housing", "target", "global", "us", "american",
    "venture", "working", "human", "social", "intellectual", "legal", "corporate", "executive", "managing", "limited", "strategic", "channel", "business", "power", "supply", "renewable",
    "solar", "wind", "clean", "high", "low", "elementary", "middle", "office", "kitchen", "bathroom", "wedding", "corporate", "cold", "self", "external", "internal", "object", "block", "local",
    "mechanical", "electrical", "civil", "chemical", "systems", "site", "reliability", "platform", "prompt", "reverse", "social", "under", "new", "building", "road", "water", "gas", "job",
    "draft", "working", "job", "page", "section", "article", "movie", "book", "song", "course", "project", "official", "document", "subject", "email", "blog", "post", "chapter", "sub", "select",
    "if", "when", "for", "to", "from", "at", "in", "on", "of", "and", "or", "with", "by", "is", "are", "was", "has", "have", "dear", "hi", "hello", "call", "contact", "see", "write", "visit",
    "create", "add", "use", "open", "check", "find", "get", "make", "send", "please", "thanks", "thank", "q1", "q2", "q3", "q4", "north", "south", "east", "west", "monday", "tuesday",
    "wednesday", "thursday", "friday", "saturday", "sunday", "bar", "coffee", "black", "super", "core", "growth", "seed", "stem", "red", "white", "blue", "green", "federal", "reserve", "world", "food",
];

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "company named after its trade",
        entity: "ORGANIZATION",
        pattern: concat!(
            r"(?:^|[^\p{L}\p{N}_/.-])(?P<v>(?:(?:(?:St|Mt|Ft)\.|[A-Z][A-Za-z'’]*(?:-[A-Z][A-Za-z]+)?|[A-Z]&[A-Z]|\d(?:st|nd|rd|th)) (?:& |and |of (?:the )?)?){1,4}",
            trades!(),
            r"(?:,? (?:LLC|L\.L\.C\.|Inc\.?|INC\.?|Co\.|Corp\.?|LLP|PLLC|P\.C\.|LP))?)(?:[^\p{L}\p{N}_-]|$)"
        ),
        check: is_company,
        finds: &[
            ("send the MSA to Tri-County Roofing.", "Tri-County Roofing"),
            ("pool repairs, Aqua-Tech Pools quote", "Aqua-Tech Pools"),
            (
                "box c GREAT LAKES MARINA SUPPLY, box",
                "GREAT LAKES MARINA SUPPLY",
            ),
            ("from Lone Star Fabrication about", "Lone Star Fabrication"),
        ],
        ignores: &[
            "our Customer Insurance",
            "a Real Estate",
            "Home Insurance",
            "Cloud Storage",
            "The Strategic Partners",
            "Property Title",
        ],
    },
    Rule {
        name: "parish of a church",
        entity: "ORGANIZATION",
        pattern: r"(?-u:\b)(?P<v>(?:First|Second|Third|Grace|Trinity|Calvary|Bethel|Zion|Emmanuel|Immanuel|Faith|Hope|New|Mount|Mt\.?|St\.?|Saint|Our)(?: [A-Z][A-Za-z.'’]+){0,3} (?:Baptist|Lutheran|Methodist|Presbyterian|Episcopal|Catholic|Pentecostal|Church|Parish|Chapel|Cathedral)(?: Church)?(?: of(?: the)? [A-Z][a-z]+(?: [A-Z][a-z]+)?)?)",
        check: |_| true,
        finds: &[(
            "Mention First Baptist of Garland and",
            "First Baptist of Garland",
        )],
        ignores: &["the Catholic Church"],
    },
    Rule {
        name: "street in lowercase",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?:on|at|off|near|by|from|of|live at|lives at|w|and|corner of|addr|address|adress) (?P<v>(?:\d{1,5} )?(?:(?:n|s|e|w|north|south|east|west) )?(?:[a-z]{3,16}|\d{1,3}(?:st|nd|rd|th))(?: [a-z]{3,16})? (?:st|ave|rd|blvd|dr|ln|pkwy|hwy|ct|cir|street|avenue|road|boulevard|drive|lane|parkway|highway)|(?:hwy|highway|route|rt|rr|county road|cr) \d{1,4}(?: box \d{1,4})?)(?-u:\b)",
        check: is_street,
        finds: &[
            ("the lady at cvs on broad st says", "broad st"),
            ("the one on hwy 60 til june", "hwy 60"),
        ],
        ignores: &[
            "on the road",
            "on a hard drive",
            "at the same st",
            "from google drive",
        ],
    },
    Rule {
        name: "number behind its American label",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)(?i:policy|claim|loan|acct|account|a/c|order|conf(?:irmation)?|reservation|case|cause|docket|arrest|booking|citation|report|permit|prescription|rx|member|subscriber|group|insurance|medicaid|medicare|mbi|npi|dea|mrn|chart|patient|parcel|apn|deed|quote|estimate|work order|wo|rma|state id|tin|check|ck|badge|employee|tag|plate|license|licence|dl|permit|serial|kenteken|kennzeichen|immatriculation|plaque|targa|asset|file|receipt|contract|lease|tracking|pin|locker|box|suite|store)(?i:[ ]?(?:no\.?|number|num|nbr|#|id|code|ref|card|ending in|ending|ends in|ends|is|was|:|=)){0,3}[ ]?#?[ ]?(?P<v>#?[A-Z0-9]+(?:-[A-Z0-9]+|[ /][A-Z]{0,3}\d[A-Z0-9]*){0,4})(?-u:\b)",
        check: is_label_number,
        finds: &[
            ("State Farm policy 49-XK-8821-3. Write", "49-XK-8821-3"),
            ("conf # JPM99A1X7 ok", "JPM99A1X7"),
            ("loan 0081-447192-3, borrower", "0081-447192-3"),
            ("DL R552-7719-4480 WI", "R552-7719-4480"),
            ("cash, tag RTX 4471.", "RTX 4471"),
            ("kenteken KX-418-B, prijs", "KX-418-B"),
        ],
        ignores: &[
            "order 2026",
            "group 12",
            "report 2026-11",
            "case 12",
            "check 1 2 3",
            "account 1000 EUR",
        ],
    },
    Rule {
        name: "number of an apartment",
        entity: "LOCATION",
        pattern: r"(?-u:\b)(?i:apt|apartment|appt|appartement)\.? ?#?(?P<v>\d{1,4}[A-Za-z]?|[A-Z]-?\d{0,4})(?-u:\b)",
        check: |m| m.is_whole(),
        finds: &[("ok so apt 3C at", "3C")],
        ignores: &["apt install", "apt update"],
    },
    Rule {
        name: "street with a number for a name",
        entity: "LOCATION",
        pattern: r"(?i)(?-u:\b)(?P<v>\d{2,5} (?:[nsew]|north|south|east|west)\.? (?:\d{1,3}(?:st|nd|rd|th)|[a-z]{4,14})(?: (?:st|ave|rd|blvd|dr|ln|street|avenue|road|drive))?)(?-u:\b)",
        check: |m| {
            let last = m
                .value()
                .rsplit(' ')
                .next()
                .unwrap_or_default()
                .to_lowercase();
            last.starts_with(|c: char| c.is_ascii_digit())
                || [
                    "st", "ave", "rd", "blvd", "dr", "ln", "street", "avenue", "road", "drive",
                ]
                .contains(&last.as_str())
        },
        finds: &[("apt at 2281 w 41st. can", "2281 w 41st")],
        ignores: &["30 s timeout", "10 w light"],
    },
    Rule {
        name: "party of a line of an account",
        entity: "ORGANIZATION",
        pattern: r"(?-u:\b)(?:ACH (?:CREDIT|DEBIT|PMT|PAYMENT)|POS (?:PURCHASE|DEBIT|REFUND)|CHECKCARD(?: \d{4})?|(?:DEBIT CARD |RECURRING )?PURCHASE(?: AUTHORIZED ON \d\d/\d\d)?|ZELLE (?:PAYMENT )?(?:FROM|TO)|WIRE (?:FROM|TO)|VENMO (?:FROM|TO)|ACHAT CB|PAIEMENT CB|CARTE \d\d/\d\d(?:/\d\d)?|VIR(?:EMENT)? (?:DE|SEPA(?: RECU)?(?: DE)?|INST)|PRLV(?: SEPA)?|PRELEVEMENT)[ ]+(?P<v>[A-Z][A-Z&'’.*-]{2,}(?: [A-Z0-9&#*][A-Z0-9&'’.*-]+){0,5})(?:[ ]+[-+$€\d(]|[ ]{2,}|[;|,\n]|$)",
        check: |m| {
            let first = m.value().split(' ').next().unwrap_or_default();
            !["RETURN", "FEE", "REVERSAL", "ORDER", "ORDERS"].contains(&first)
        },
        finds: &[
            (
                "11/04 ACH CREDIT SAGEBRUSH FEED PAYROLL +1,204.55;",
                "SAGEBRUSH FEED PAYROLL",
            ),
            ("PRLV SEPA GARAGE KERVELLA  120,00", "GARAGE KERVELLA"),
        ],
        ignores: &["a PURCHASE ORDER", "PURCHASE ORDER 12"],
    },
    Rule {
        name: "phone number spelled in English",
        entity: "PHONE_NUMBER",
        pattern: r"(?i)(?-u:\b)(?P<v>(?:(?:zero|oh|one|two|three|four|five|six|seven|eight|nine|double|triple|eight hundred)[ ,.-]{1,3}){6,14}(?:zero|oh|one|two|three|four|five|six|seven|eight|nine))(?-u:\b)",
        check: |m| {
            !m.value().to_lowercase().contains("one, two, three")
                && !m.value().to_lowercase().contains("one two three four five")
        },
        finds: &[(
            "back at five one three, five five five, oh one two eight\"",
            "five one three, five five five, oh one two eight",
        )],
        ignores: &["count one two three four five six seven", "one or two"],
    },
    Rule {
        name: "name of a wireless network before its key",
        entity: "HOSTNAME",
        pattern: r"(?i)(?-u:\b)(?:network|wi-?fi|ssid|r[ée]seau|wlan)(?: name)?(?: is|:| =| c'est| called)? (?P<v>[A-Za-z][\w.'-]{3,})[ ,]{1,2}(?:and (?:the )?|et (?:le )?)?(?:pw|pwd|pass|password|passcode|mdp|key|code|mot de passe)(?-u:\b)",
        check: |m| {
            let value = m.value();
            value.contains(['_', '-'])
                || value.contains(char::is_uppercase)
                || value.contains(|c: char| c.is_ascii_digit())
        },
        finds: &[("network is Petrakis_Guest pw x", "Petrakis_Guest")],
        ignores: &["the wifi guest password", "network admin password"],
    },
    Rule {
        name: "number of an officer or a store",
        entity: "CUSTOMER_REF",
        pattern: r"(?-u:\b)(?:(?i:officer|ofc\.?|deputy|trooper|detective|sgt\.?|sergeant|badge)[^\n,;#]{0,30}|(?i:store|branch|location|shop|magasin|agence|restaurant) ?)(?P<v>#\d{2,6})(?-u:\b)",
        check: |_| true,
        finds: &[
            ("officer D. Yoon #4417, suspect", "#4417"),
            ("Store #0417, Assistant", "#0417"),
        ],
        ignores: &["issue #4417", "shop for #1"],
    },
    Rule {
        name: "initials of a child",
        entity: "PERSON",
        pattern: r"(?i:child|children|minor|student|pupil|patient|[ée]l[èe]ve|enfant|mineure?|initials|initiales|kind)(?: is|:| est)? (?P<v>(?:[A-Z]\. ?){2,3})",
        check: |_| true,
        finds: &[("Child: B.H., born", "B.H.")],
        ignores: &["child is here"],
    },
    Rule {
        name: "last digits of a number",
        entity: "NATIONAL_ID",
        pattern: r"(?i)(?-u:\b)(?:ssn|social|social security(?: number)?|card(?: on file)?|acct|account|visa|mastercard|amex|debit)(?:'s)? ?(?:last (?:4|four)(?: digits)?|ending(?: in)?|ends(?: in| with)?|last4)(?: is| are)? ?[:#=]? ?(?P<v>\d{4})(?-u:\b)",
        check: |_| true,
        finds: &[
            ("SSN LAST 4 8831 ARREST", "8831"),
            ("card on file ending 4410.", "4410"),
        ],
        ignores: &["last 4 8831"],
    },
];

fn is_company(m: &Match) -> bool {
    let words: Vec<String> = m
        .value()
        .split([' ', '-'])
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .collect();
    let head = &words[..words.len() - 1];
    // The first word opens a sentence or a title: one more must say something.
    let first = head.first().map_or("", String::as_str);
    let written: Vec<&str> = m.value().split([' ', '-']).collect();
    // "PTP Hardware": an acronym alone says what, not who.
    let acronym = |at: usize| {
        let word = written[at];
        word.len() <= 4 && head.len() == 1 && word.chars().all(|c| c.is_ascii_uppercase())
    };
    let told = head
        .iter()
        .enumerate()
        .filter(|(at, word)| !KINDS.contains(&word.as_str()) && word.len() >= 3 && !acronym(*at))
        .count();
    let name = |word: &String| is_family(word) || is_given(word) || !is_in_dictionary(word);
    // "Walk-in Market" of a list: two words of the dictionary prove a name only
    // when nothing of the kind is a title.
    told >= 1 && !KINDS.contains(&first) && (head.len() >= 2 || head.iter().any(name))
}

fn is_street(m: &Match) -> bool {
    #[rustfmt::skip]
    const NOT_STREETS: &[&str] = &[
        "the", "a", "an", "this", "that", "my", "your", "our", "his", "her", "their", "same", "hard", "google", "shared", "usb", "flash", "test", "other", "next", "last", "every", "one", "two",
        "open", "long", "main hard", "external", "network", "cloud", "zip", "disk", "tape", "down", "dirt", "side", "back", "wrong", "right", "left", "whole", "fast", "slow", "bus", "bike", "off",
    ];
    !m.value().split(' ').any(|word| NOT_STREETS.contains(&word)) && m.is_whole()
}

/// Digits enough, and neither a date, an amount nor a count.
fn is_label_number(m: &Match) -> bool {
    let value = m.value();
    let digits = value.bytes().filter(u8::is_ascii_digit).count();
    let letters = value.bytes().filter(u8::is_ascii_uppercase).count();
    let groups: Vec<&str> = value.split([' ', '/', '-']).collect();
    let year =
        |group: &&str| group.len() == 4 && (group.starts_with("19") || group.starts_with("20"));
    let dated = groups.iter().any(year) && digits <= 8 && letters == 0;
    let label = m.before(16).to_lowercase();
    let plate = ["tag", "plate", "kenteken", "kennzeichen", "plaque", "targa"]
        .iter()
        .any(|word| label.contains(word));
    let words = !plate
        && value.contains(' ')
        && groups
            .iter()
            .any(|group| group.len() >= 3 && group.bytes().all(|b| b.is_ascii_uppercase()));
    let after = m.after(8);
    let unit = after.trim_start().starts_with(['€', '$', '%', '£'])
        || after.starts_with(" EUR")
        || after.starts_with(" USD")
        || after.starts_with(':');
    (digits >= 4 || plate && digits >= 2 && letters >= 2)
        && !dated
        && !words
        && !unit
        && (digits >= 5 || letters >= 1)
        && m.is_whole()
}
