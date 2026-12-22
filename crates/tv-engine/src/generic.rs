//! Names that identify nobody: countries, and the bodies, titles and meetings
//! that every organisation has.

use std::ops::Range;
use std::sync::LazyLock;

use crate::handles::is_given_name;
use crate::lexicon::is_public_name;
use crate::pattern::Regex;
use crate::words::{is_in_dictionary, is_inflected, is_ordinary};

/// Countries, continents, seas and planets, in French and English, then the
/// most frequent ones in the languages of our users.
#[rustfmt::skip]
const COUNTRIES: &[&str] = &[
    // States as large as countries. Georgia, Virginia and others are also first names.
    "alabama", "alaska", "arizona", "arkansas", "california", "californie", "colorado", "connecticut", "florida", "floride", "idaho", "illinois", "iowa", "kansas", "kentucky", "louisiana", "louisiane",
    "maryland", "massachusetts", "michigan", "minnesota", "mississippi", "missouri", "nebraska", "nevada", "new hampshire", "new jersey", "new mexico", "north carolina", "ohio", "oklahoma", "oregon",
    "pennsylvania", "pennsylvanie", "south carolina", "tennessee", "texas", "utah", "vermont", "wisconsin", "wyoming",
    "afghanistan", "albania", "albanie", "algeria", "algérie", "andorra", "andorre", "angola", "argentina", "argentine", "armenia", "arménie",
    "australia", "australie", "austria", "autriche", "azerbaijan", "azerbaïdjan", "bahamas", "bahrain", "bahreïn", "bangladesh", "belarus",
    "biélorussie", "belgium", "belgique", "benin", "bénin", "bolivia", "bolivie", "bosnia", "bosnie", "bosnia and herzegovina",
    "bosnie-herzégovine", "botswana", "brazil", "brésil", "bulgaria", "bulgarie", "burkina faso", "burundi", "cambodia", "cambodge", "cameroon",
    "cameroun", "canada", "cap-vert", "cape verde", "centrafrique", "chad", "tchad", "chile", "chili", "china", "chine", "colombia", "colombie",
    "comores", "congo", "costa rica", "croatia", "croatie", "cuba", "cyprus", "chypre", "czechia", "czech republic", "tchéquie",
    "république tchèque", "denmark", "danemark", "djibouti", "ecuador", "équateur", "egypt", "égypte", "estonia", "estonie", "ethiopia", "éthiopie",
    "finland", "finlande", "france", "gabon", "gambia", "gambie", "georgia", "géorgie", "germany", "allemagne", "ghana", "greece", "grèce",
    "guatemala", "guinea", "guinée", "haiti", "haïti", "honduras", "hungary", "hongrie", "iceland", "islande", "india", "inde", "indonesia",
    "indonésie", "iran", "iraq", "irak", "ireland", "irlande", "israel", "israël", "italy", "italie", "ivory coast", "côte d'ivoire", "jamaica",
    "jamaïque", "japan", "japon", "jordan", "jordanie", "kazakhstan", "kenya", "kosovo", "kuwait", "koweït", "laos", "latvia", "lettonie",
    "lebanon", "liban", "liberia", "libya", "libye", "liechtenstein", "lithuania", "lituanie", "luxembourg", "madagascar", "malaysia", "malaisie",
    "mali", "malta", "malte", "mauritania", "mauritanie", "mauritius", "maurice", "mexico", "mexique", "moldova", "moldavie", "monaco",
    "mongolia", "mongolie", "montenegro", "monténégro", "morocco", "maroc", "mozambique", "myanmar", "birmanie", "namibia", "namibie", "nepal",
    "népal", "netherlands", "pays-bas", "new zealand", "nouvelle-zélande", "nicaragua", "niger", "nigeria", "nigéria", "north korea",
    "corée du nord", "north macedonia", "macédoine du nord", "norway", "norvège", "oman", "pakistan", "palestine", "panama", "paraguay", "peru",
    "pérou", "philippines", "poland", "pologne", "portugal", "qatar", "romania", "roumanie", "russia", "russie", "rwanda", "saudi arabia",
    "arabie saoudite", "senegal", "sénégal", "serbia", "serbie", "singapore", "singapour", "slovakia", "slovaquie", "slovenia", "slovénie",
    "somalia", "somalie", "south africa", "afrique du sud", "south korea", "corée du sud", "corée", "korea", "spain", "espagne", "sri lanka",
    "sudan", "soudan", "sweden", "suède", "switzerland", "suisse", "syria", "syrie", "taiwan", "taïwan", "tanzania", "tanzanie", "thailand",
    "thaïlande", "togo", "tunisia", "tunisie", "turkey", "turquie", "türkiye", "uganda", "ouganda", "ukraine", "united arab emirates",
    "émirats arabes unis", "united kingdom", "royaume-uni", "great britain", "britain", "grande-bretagne", "england", "angleterre", "scotland",
    "écosse", "bretagne", "brittany", "occitanie", "grand est", "normandie", "normandy", "nouvelle-aquitaine", "aquitaine", "île-de-france", "ile-de-france", "hauts-de-france", "pays de la loire", "centre-val de loire", "bourgogne-franche-comté", "bourgogne", "auvergne-rhône-alpes", "auvergne", "provence", "provence-alpes-côte d'azur", "paca", "corse", "corsica", "alsace", "bavaria", "bavière", "bayern", "catalonia", "catalogne", "cataluña", "andalusia", "andalousie", "andalucía", "tuscany", "toscane", "toscana", "lombardy", "lombardie", "sicily", "sicile", "sicilia", "yorkshire", "cornwall", "flandre", "flanders", "wallonie", "wallonia", "québec", "ontario", "midlands", "midwest", "southwest", "northeast", "southeast", "northwest", "pacific northwest", "new england", "west coast", "east coast", "gulf coast", "bay area", "deep south", "great plains", "rust belt", "sun belt", "mid-atlantic", "tri-state area", "east anglia", "wales", "pays de galles", "northern ireland", "irlande du nord", "united states", "états-unis", "united states of america",
    "uruguay", "uzbekistan", "ouzbékistan", "venezuela", "vénézuela", "vietnam", "viêt nam", "yemen", "yémen", "zambia", "zambie", "zimbabwe",
    "uk", "u.k.", "usa", "u.s.", "u.s.a.", "us", "uae", "ue", "eu",
    "europe", "africa", "afrique", "asia", "asie", "america", "amérique", "north america", "amérique du nord", "south america",
    "amérique du sud", "latin america", "amérique latine", "oceania", "océanie", "antarctica", "antarctique", "middle east", "moyen-orient",
    "european union", "union européenne", "maghreb", "scandinavia", "scandinavie", "balkans", "benelux", "apac", "emea", "latam", "dach",
    "western europe", "eastern europe", "central europe", "southeast asia", "martinique", "guadeloupe", "guyane", "mayotte", "la réunion",
    "nouvelle-calédonie", "atlantic", "atlantique", "pacific", "pacifique", "mediterranean", "méditerranée", "arctic", "arctique",
    "nile", "nil", "amazon river", "danube", "rhine", "rhin", "alps", "alpes", "pyrenees", "pyrénées", "himalaya", "sahara", "mercury", "mercure", "venus", "vénus", "earth", "terre", "mars", "jupiter", "saturn", "saturne", "uranus", "neptune", "pluto", "pluton",
    "deutschland", "österreich", "schweiz", "frankreich", "spanien", "italien", "belgien", "niederlande", "polen", "england", "europa",
    "españa", "francia", "alemania", "italia", "méxico", "brasil", "suiza", "inglaterra", "estados unidos", "reino unido", "germania",
    "spagna", "svizzera", "regno unito", "stati uniti", "portogallo", "frança", "alemanha", "espanha", "suíça", "nederland", "duitsland",
    "frankrijk", "belgië", "spanje", "polska", "niemcy", "francja", "hiszpania", "danmark", "norge", "sverige", "suomi",
];

/// Whether a place is a country or larger.
pub(crate) fn is_country(value: &str) -> bool {
    let value = value.to_lowercase();
    let value = value.trim_matches(|c: char| !c.is_alphanumeric());
    let bare = ["l'", "l’", "la ", "le ", "les ", "the "]
        .iter()
        .find_map(|article| value.strip_prefix(article));
    COUNTRIES.contains(&value) || bare.is_some_and(|value| COUNTRIES.contains(&value))
}

/// Companies and products that everybody uses, talked about like tools.
/// Somebody's employer or customer is masked all the same: see
/// [`is_household_name`].
#[rustfmt::skip]
const HOUSEHOLD: &[&str] = &[
    "google", "microsoft", "notion", "slack", "figma", "jira", "confluence", "airtable", "clickup", "basecamp", "github", "copilot", "chatgpt", "claude code", "gemini", "apple", "amazon", "meta", "facebook", "instagram", "whatsapp", "messenger", "telegram", "signal", "discord", "linkedin", "twitter", "x", "tiktok", "snapchat", "youtube",
    "netflix", "spotify", "deezer", "twitch", "reddit", "pinterest", "wikipedia", "uber", "uber eats", "deliveroo", "airbnb", "booking", "booking.com", "expedia", "tripadvisor", "blablacar", "vinted",
    "leboncoin", "ebay", "aliexpress", "temu", "shein", "zalando", "paypal", "visa", "mastercard", "american express", "amex", "revolut", "wise", "western union", "klarna", "sumup", "zettle",
    "samsung", "sony", "lg", "philips", "panasonic", "bosch", "siemens", "huawei", "xiaomi", "lenovo", "dell", "hp", "asus", "acer", "brother", "epson", "canon", "nikon", "gopro", "garmin", "fitbit",
    "nintendo", "playstation", "xbox", "synology", "qnap", "ubiquiti", "mikrotik", "cisco", "juniper", "fortinet", "netgear", "tp-link", "cloudflare", "ovh", "ovhcloud", "scaleway", "hetzner", "digitalocean",
    "heroku", "vercel", "netlify", "oracle", "sap", "salesforce", "hubspot", "zendesk", "servicenow", "workday", "bamboohr", "payfit", "docusign", "dropbox", "adobe", "photoshop", "canva", "miro", "asana", "trello",
    "monday.com", "zoom", "teams", "microsoft teams", "google meet", "linear", "monday", "google workspace", "google calendar", "google analytics", "microsoft 365", "office 365", "power bi", "tableau", "snowflake", "databricks", "airflow", "outlook", "gmail", "excel", "word", "powerpoint", "sharepoint", "onedrive", "google drive", "google sheets", "google docs", "google maps", "waze", "shopify", "prestashop", "wordpress", "woocommerce",
    "magento", "wix", "squarespace", "mailchimp", "zapier", "quickbooks", "xero", "sage", "pennylane", "qonto", "keepass", "bitwarden", "1password", "lastpass", "okta", "auth0", "singpass", "doctolib", "ameli",
    "dhl", "ups", "fedex", "usps", "royal mail", "la poste", "colissimo", "chronopost", "mondial relay", "dpd", "gls", "hermes", "evri", "nz post", "australia post", "canada post", "postnl", "correos",
    "toyota", "volkswagen", "renault", "peugeot", "citroën", "ford", "honda", "nissan", "hyundai", "kia", "bmw", "mercedes", "mercedes-benz", "audi", "tesla", "volvo", "fiat", "skoda", "dacia", "michelin",
    "airbus", "boeing", "air france", "ryanair", "easyjet", "lufthansa", "british airways", "klm", "emirates", "delta", "sncf", "ratp", "eurostar", "thalys", "trainline", "flixbus", "amtrak", "deutsche bahn", "renfe", "trenitalia",
    "carrefour", "auchan", "intermarché", "lidl", "aldi", "monoprix", "franprix", "tesco", "sainsbury's", "asda", "waitrose", "walmart", "target", "costco", "kroger", "walgreens", "cvs", "shoprite", "woolworths", "coles", "bunnings",
    "ikea", "leroy merlin", "castorama", "home depot", "screwfix", "b&q", "argos", "currys", "fnac", "darty", "boulanger", "decathlon", "zara", "h&m", "nike", "adidas", "puma", "sephora", "boots", "starbucks", "mcdonald's", "burger king", "kfc", "subway",
    "dairy queen", "chase", "bank of america", "wells fargo", "capital one", "citibank", "state farm", "geico", "allstate", "aetna", "cigna", "humana", "dollar general", "dollar tree", "wendy's", "chick-fil-a", "dunkin", "publix",
    "lowe's", "best buy", "ace hardware", "zelle", "venmo", "cash app", "turbotax", "h&r block", "adp", "zillow", "craigslist", "doordash", "grubhub", "lyft", "pizza hut", "domino's", "taco bell", "trader joe's", "whole foods", "cvs pharmacy",
    "argo cd", "balena etcher", "balenaetcher", "mosquitto", "sonoff", "sonoff dongle", "bt smart hub", "orange money", "canara bank", "procon", "home assistant", "raspberry pi",
    "disney", "pixar", "marvel", "geodis", "heppner", "kuehne+nagel", "db schenker", "pagerduty", "opsgenie", "datadog", "new relic", "splunk", "dynatrace", "grafana labs", "mistral ai", "openai", "anthropic",
    "proximus", "telenet", "bt", "virgin media", "plusnet", "sunrise telecom", "swisscom", "bell canada", "rogers", "telus", "vidéotron", "videotron", "fido", "movistar", "telefónica", "telefonica", "vodacom", "safaricom", "airtel", "jio", "optus", "telekom", "deutsche telekom", "iliad", "free mobile", "bouygues", "red by sfr", "sosh",
    "the economist", "financial times", "wall street journal", "washington post", "new yorker", "the times", "the telegraph", "daily mail", "le figaro", "libération", "les échos", "l'équipe", "ouest-france", "le parisien", "mediapart", "le temps", "le soir", "le devoir", "la presse", "radio-canada", "der spiegel", "die zeit", "el país", "el mundo", "corriere della sera", "la repubblica", "bloomberg", "associated press", "france inter", "france info", "rtbf", "arte",
    "eventbrite", "ticketmaster", "fnac spectacles", "meetup", "doodle", "surveymonkey", "typeform", "substack", "patreon", "etsy", "gofundme", "strava", "duolingo", "blablalines", "citymapper", "tinder", "bumble", "hinge", "onlyfans",
    "sncb", "nmbs", "stib", "cff", "sbb", "tcl", "via rail", "air canada", "national express", "national rail", "greyhound", "iberia", "vueling", "transavia", "brussels airlines", "turkish airlines", "qatar airways", "air algérie", "royal air maroc",
    "canadian tire", "tim hortons", "ikea family", "marks & spencer", "john lewis", "morrisons", "delhaize", "colruyt", "migros", "coop", "metro", "casino", "super u", "picard", "biocoop", "nespresso", "greggs", "costa coffee", "pret a manger",
    "edf", "engie", "enedis", "totalenergies", "orange", "sfr", "bouygues telecom", "vodafone", "verizon", "at&t", "t-mobile", "telstra", "o2", "ee", "comcast", "bbc", "cnn", "reuters", "le monde", "the guardian", "new york times",
];

/// What is eaten is often called after a person or a region.
#[rustfmt::skip]
const DISHES: &[&str] = &[
    "quiche", "tarte", "tartelette", "sauce", "gratin", "salade", "salad", "soupe", "soup", "pizza", "gâteau", "cake", "crêpe", "crêpes", "poulet", "chicken", "bœuf", "boeuf", "beef", "steak", "filet", "eggs", "œufs", "oeufs",
    "pêche", "poire", "peach", "pear", "potage", "velouté", "purée", "brandade", "tournedos", "carpaccio", "spaghetti", "penne", "pasta", "lasagne", "sole", "lobster", "homard", "tarta", "torta", "pastel", "bolo", "torte", "soße", "pavlova",
    "cocktail", "sandwich", "burger", "pie", "pudding", "biscuit", "choux", "pommes", "potatoes", "patatas",
];

pub(crate) fn is_dish(text: &str, range: &Range<usize>) -> bool {
    let next = text[range.end..].split_whitespace().next();
    let before = text[..range.start]
        .strip_suffix(' ')
        .and_then(|before| before.split(|c: char| !c.is_alphabetic()).next_back());
    before.is_some_and(|word| DISHES.contains(&word.to_lowercase().as_str()))
        || next.is_some_and(|word| {
            let word = word.trim_end_matches(|c: char| !c.is_alphabetic());
            matches!(
                word,
                "salad"
                    | "soup"
                    | "sauce"
                    | "pizza"
                    | "sandwich"
                    | "sponge"
                    | "pudding"
                    | "crumble"
            )
        })
}

/// Events the whole world watches.
#[rustfmt::skip]
const EVENTS: &[&str] = &[
    "tour de france", "giro d'italia", "vuelta", "roland-garros", "roland garros", "wimbledon", "us open", "australian open", "super bowl", "world cup", "fifa world cup", "rugby world cup", "coupe du monde", "champions league",
    "ligue des champions", "six nations", "olympics", "olympic games", "jeux olympiques", "paralympics", "eurovision", "oktoberfest", "burning man", "glastonbury", "coachella", "fête de la musique", "festival de cannes", "cannes festival", "berlinale",
    "oscars", "golden globes", "grammys", "nobel prize", "prix nobel", "goncourt", "expo 2025", "ces", "mobile world congress", "web summit", "vivatech", "black friday", "cyber monday", "pride", "gay pride", "chinese new year", "diwali", "eid", "carnaval de rio",
    "le mans", "24 heures du mans", "formula 1", "formula one", "grand prix", "marathon de paris", "london marathon", "boston marathon", "euro 2024", "tour de suisse", "commonwealth games",
];

/// Words that tie a company to somebody: its name then says who he is.
#[rustfmt::skip]
const TIES: &[&str] = &[
    "chez", "client", "customer", "employer", "employeur", "employee", "employé", "employée", "works", "work", "worked", "working", "travaille", "travaillait", "salarié", "salariée", "hired", "embauché", "embauchée", "joined", "supplier", "fournisseur",
    "contract", "contrat", "signed", "signé", "acquisition", "acquire", "merger", "confidential", "confidentiel", "lawsuit", "versus", "engineer", "manager", "director", "directeur", "directrice", "ceo", "cfo", "intern", "stagiaire", "société",
    "company", "entreprise", "account", "prospect", "lead", "deal", "devis", "offre", "offer", "pitch", "bewerbung", "kunde", "cliente", "ingénieur", "consultant", "consultante", "consulting", "poste",
];

/// "a table called tblx", "un fichier nommé brouillon", "a named tuple": the
/// thing that has the name stands right before the verb, or follows it.
pub(crate) fn is_thing_named(before: &str, name: &str) -> bool {
    #[rustfmt::skip]
    const THINGS: &[&str] = &[
        "function", "functions", "method", "variable", "constant", "column", "columns", "table", "view", "file", "files", "folder", "directory", "field", "fields", "struct", "class", "type", "enum", "trait", "interface", "branch", "tag", "commit", "container", "pod", "service", "package", "module", "crate", "library", "lib", "image", "bucket", "key", "topic", "queue", "job", "task", "script", "command", "flag", "option", "parameter", "argument", "property", "attribute", "element", "label", "index", "database", "schema", "role", "group", "volume", "network", "namespace", "cluster", "server", "app", "application", "tool", "project", "product", "feature", "plugin", "extension", "tab", "sheet", "page", "macro", "lifetime", "binary", "test", "workflow", "stage", "step", "theme", "font", "colour", "color", "book", "film", "movie", "song", "game", "band", "disease", "dish",
        "fonction", "méthode", "constante", "colonne", "fichier", "dossier", "répertoire", "champ", "classe", "branche", "conteneur", "paquet", "bibliothèque", "clé", "tâche", "commande", "paramètre", "propriété", "élément", "étiquette", "base", "schéma", "groupe", "réseau", "serveur", "outil", "projet", "produit", "feuille", "onglet", "livre", "chanson", "jeu", "maladie", "plat", "logiciel",
    ];
    // "a named tuple"
    let article = before
        .trim_end()
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .is_some_and(|word| matches!(word.to_lowercase().as_str(), "a" | "the" | "no" | "each"));
    article
        || THINGS.contains(&name)
        || before
            .rsplit(['.', '\n', ','])
            .next()
            .unwrap_or_default()
            .split(|c: char| !c.is_alphabetic())
            .filter(|word| !word.is_empty())
            .rev()
            .take(3)
            .any(|word| THINGS.contains(&word.to_lowercase().as_str()))
}

pub(crate) fn is_household(lower: &str) -> bool {
    HOUSEHOLD.contains(&lower)
}

/// Whether a name is an event everybody knows, or a company named like a tool
/// and not as somebody's employer, customer or supplier.
pub(crate) fn is_household_name(text: &str, range: &Range<usize>) -> bool {
    let value = text[range.clone()].to_lowercase();
    let value = value.trim_matches(|c: char| !c.is_alphanumeric());
    let bare = ["the ", "le ", "la ", "les ", "l'", "l’"]
        .iter()
        .find_map(|article| value.strip_prefix(article))
        .unwrap_or(value);
    if EVENTS.contains(&value) || EVENTS.contains(&bare) {
        return true;
    }
    // Nobody is hired by a spreadsheet.
    const PROGRAMS: &[&str] = &[
        "excel",
        "powerpoint",
        "outlook",
        "photoshop",
        "gmail",
        "whatsapp",
        "power bi",
        "google sheets",
        "google docs",
    ];
    PROGRAMS.contains(&bare)
        || (HOUSEHOLD.contains(&value) || HOUSEHOLD.contains(&bare)) && !is_tied(text, range)
}

/// The same for a company or a person seen by a model, with all the names that
/// encyclopedias describe. Never for a place: films are called after towns.
pub(crate) fn is_known_everywhere(text: &str, range: &Range<usize>) -> bool {
    let value = text[range.clone()].to_lowercase().replace('’', "'");
    let value = value.trim_matches(|c: char| !c.is_alphanumeric());
    let bare = value.strip_prefix("the ").unwrap_or(value);
    is_household_name(text, range)
        || (is_public_name(value) || is_public_name(bare) || is_compared(&text[..range.start]))
            && !is_private(text, range)
}

/// Words of business between two parties.
#[rustfmt::skip]
const BUSINESS: &[&str] = &[
    "invoice", "invoices", "invoiced", "paid", "pay", "pays", "payment", "owes", "owe", "unpaid", "overdue", "reminder", "refund", "order", "ordered", "quote", "proposal", "renewal", "renew", "onboarding", "tender", "bid", "audit", "visit", "visited", "meeting", "met", "call", "called", "phone", "email", "emailed", "mail", "address", "deliver", "delivered", "delivery", "tenant", "landlord", "vendor", "partner", "claim", "patient", "dear", "regards", "team", "negotiate", "negotiation", "negotiating", "interview",
    "facture", "factures", "facturer", "facturé", "payé", "paye", "payer", "paiement", "règlement", "doit", "impayé", "impayés", "impayée", "relance", "relancer", "remboursement", "commande", "commandé", "livrer", "livré", "livraison", "proposition", "renouvellement", "audit", "visite", "réunion", "rendez-vous", "rdv", "appel", "appeler", "appelé", "rappeler", "téléphone", "mail", "courriel", "adresse", "locataire", "bailleur", "partenaire", "prestataire", "sinistre", "négociation", "négocier", "entretien", "cher", "chère", "cordialement", "mission", "chantier", "dossier",
    "rechnung", "angebot", "auftrag", "lieferant", "factura", "proveedor", "pedido", "fattura", "fornitore", "ordine",
];

/// Whether the words around a name speak of business between two parties, or
/// the name fills a field. A customer may be called like a band or a
/// newspaper, and nothing but its place in the text tells them apart.
pub(crate) fn is_private(text: &str, range: &Range<usize>) -> bool {
    let before = text[..range.start].trim_end_matches([' ', '*']);
    let field = before.ends_with([':', '|', ';', '=', '\t', '"', '\'', '<', '/', '@'])
        || text[range.end..].starts_with(['|', ';', '\t', '"', '\'', '@', '/', '=']);
    field || speaks_of_business(text, range)
}

/// The same, without the place of the name: "Artiste : Orelsan" is a field of
/// a catalogue, not of a customer file.
pub(crate) fn speaks_of_business(text: &str, range: &Range<usize>) -> bool {
    let before = text[..range.start].trim_end_matches([' ', '*']);
    let start = before.rfind(['\n', '.', '!', '?']).map_or(0, |at| at + 1);
    let start = text.ceil_char_boundary(start.max(range.start.saturating_sub(100)));
    let rest = &text[range.end..];
    let end = rest.find(['\n', '.', '!', '?']).unwrap_or(rest.len());
    let end = text.floor_char_boundary((range.end + end).min(range.end + 60));
    let business = |piece: &str| {
        let words = words_of(piece);
        words.iter().enumerate().any(|(i, word)| {
            // "They met at a concert"
            let next = words.get(i + 1).map_or("", String::as_str);
            let place = word == "met" && matches!(next, "at" | "in" | "on" | "during");
            BUSINESS.contains(&word.as_str()) && !place
        })
    };
    is_tied(text, range) || business(&text[start..range.start]) || business(&text[range.end..end])
}

/// "Toyota Yaris", "Samsung Galaxy": a brand, then one of its products.
pub(crate) fn is_branded(value: &str) -> bool {
    let lower = value.to_lowercase();
    lower.split_once(' ').is_some_and(|(brand, product)| {
        HOUSEHOLD.contains(&brand)
            && !is_given_name(brand)
            && !product.split(' ').any(crate::lexicon::is_family)
            && product.split(' ').count() <= 2
            && !crate::lexicon::is_given(brand)
    })
}

/// "difference between Foo and Bar": what is compared is a product.
fn is_compared(before: &str) -> bool {
    static COMPARED: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:diff[ée]rences? entre|differences? between|alternatives? (?:à|to))(?: \S+){0,2}(?: et| and| ou| or)? $").ok()
    });
    let line = before.rsplit('\n').next().unwrap_or_default();
    let line = &line[line.ceil_char_boundary(line.len().saturating_sub(80))..];
    COMPARED
        .as_ref()
        .is_some_and(|compared| compared.is_match(line))
}

/// "PayPal Service", "Amazon Support": who signs a letter that anybody gets.
pub(crate) fn is_public_desk(value: &str) -> bool {
    let lower = value.to_lowercase();
    lower.split_once(' ').is_some_and(|(company, desk)| {
        HOUSEHOLD.contains(&company) && desk.split(' ').all(|word| BODIES.contains(&word))
    })
}

/// Whether the words of the sentence tie a name to somebody: an employer, a
/// customer, a supplier.
pub(crate) fn is_tied(text: &str, range: &Range<usize>) -> bool {
    let start = text[..range.start]
        .rfind(['\n', '.', '!', '?'])
        .map_or(0, |i| i + 1);
    let start = text.ceil_char_boundary(start.max(range.start.saturating_sub(80)));
    let end = text[range.end..]
        .find(['\n', '.', '!', '?'])
        .map_or(text.len(), |i| range.end + i);
    let end = text.floor_char_boundary(end.min(range.end + 40));
    // "a small company" is any company, "the company" is one.
    let tied = |piece: &str| {
        let words = words_of(piece);
        words.iter().enumerate().any(|(i, word)| {
            let any = matches!(word.as_str(), "company" | "entreprise" | "société")
                && words[i.saturating_sub(2)..i]
                    .iter()
                    .any(|word| matches!(word.as_str(), "a" | "any" | "une" | "toute"));
            // "signed up", "working days"
            let next = words.get(i + 1).map_or("", String::as_str);
            let other = matches!(next, "up" | "days" | "day" | "hours");
            // "en vente chez": a shop, nobody's employer.
            let shop = word == "chez"
                && words[i.saturating_sub(3)..i].iter().any(|word| {
                    matches!(
                        word.as_str(),
                        "vente"
                            | "acheté"
                            | "achetée"
                            | "achetés"
                            | "acheter"
                            | "disponible"
                            | "trouver"
                            | "trouvé"
                    )
                });
            TIES.contains(&word.as_str()) && !any && !other && !shop
        })
    };
    tied(&text[start..range.start]) || tied(&text[range.end..end])
}

/// Parts of an organisation, bodies and functions that are the same everywhere.
#[rustfmt::skip]
const BODIES: &[&str] = &[
    "team", "teams", "department", "dept", "division", "unit", "committee", "board", "authority", "council", "commission", "office", "desk",
    "support", "services", "operations", "development", "engineering", "marketing", "sales", "finance", "accounting", "treasury", "procurement",
    "purchasing", "logistics", "legal", "compliance", "security", "research", "resources", "management", "secretariat", "parliament",
    "government", "ministry", "senate", "congress", "court", "police", "union", "administration", "agency", "regulator", "association",
    "équipe", "équipes", "service", "pôle", "département", "direction", "comité", "conseil", "commission", "secrétariat", "ministère", "ressources",
    "comptabilité", "logistique", "achats", "ventes", "juridique", "informatique", "qualité", "recherche", "formation", "production", "maintenance",
    "parlement", "gouvernement", "sénat", "assemblée", "tribunal", "cour", "préfecture", "mairie", "banque", "centrale", "syndicat", "bureau",
    "success", "cellule", "agence", "régie", "accueil", "standard", "caisse", "sécurité", "communication", "commercial", "commerciale", "administration",
    "abteilung", "kundendienst", "buchhaltung", "vorstand", "equipo", "departamento", "dirección", "ufficio", "reparto",
];

/// Surnames that are also words of a dictionary: a capital on these says
/// nothing about which of the two is meant.
#[rustfmt::skip]
const SURNAMES: &[&str] = &[
    "smith", "baker", "cook", "taylor", "hill", "green", "brown", "white", "black", "young", "king", "wood", "woods", "hall", "clark", "wright", "walker",
    "turner", "parker", "cooper", "ward", "bell", "bailey", "cox", "gray", "grey", "price", "long", "foster", "butler", "barnes", "fisher", "hunter",
    "mason", "porter", "shaw", "rice", "stone", "fox", "west", "cole", "ford", "marsh", "bishop", "carpenter", "chandler", "weaver", "field", "fields",
    "power", "banks", "brooks", "rivers", "lake", "pond", "moss", "rose", "lane", "street", "park", "parks", "page", "day", "knight", "may", "grant",
    "carter", "archer", "gardener", "gardner", "potter", "miller", "sawyer", "slater", "thatcher", "tanner", "tyler", "wheeler", "small", "little",
    "strong", "sharp", "short", "swift", "bright", "best", "good", "rich", "noble", "church", "temple", "pope", "abbott", "dean", "sergeant", "major",
    "burns", "holmes", "waters", "flowers", "bush", "reed", "birch", "ash", "oakes", "berry", "bond", "cash", "chance", "drew", "frost", "snow", "winter",
    "summers", "wolf", "lamb", "bird", "crane", "finch", "hawk", "peacock", "swan", "drake", "bull", "hart", "buck", "steel", "silver", "gold", "glass",
    "wall", "bridges", "poole", "wells", "spring", "blair", "lee", "lang", "chase", "sage", "penny", "dollar", "gates", "jobs", "case", "read", "speed",
    "petit", "grand", "legrand", "leblanc", "blanc", "lebrun", "brun", "roux", "leroux", "noir", "legros", "gros", "lefort", "fort", "lebon", "bon", "roy", "leroy",
    "roi", "chevalier", "marchand", "boulanger", "boucher", "berger", "charpentier", "charron", "couturier", "fabre", "faure", "lefebvre", "fournier",
    "garnier", "maréchal", "mercier", "meunier", "meyer", "monnier", "pelletier", "pasteur", "tessier", "texier", "tisserand", "tailleur", "sabatier", "dubois",
    "bois", "dupont", "pont", "fontaine", "rivière", "lafont", "deschamps", "champ", "dumas", "dupré", "pré", "colline", "montagne", "roche", "larocher",
    "pierre", "perrin", "poirier", "pommier", "prunier", "cerisier", "chêne", "duchêne", "lacroix", "croix", "masson", "maçon", "maillard", "moulin",
    "dumoulin", "barbier", "baron", "comte", "leduc", "duc", "marquis", "prince", "évêque", "lévêque", "moine", "lemoine", "labbé", "abbé", "clerc",
    "leclerc", "lenoir", "legendre", "gendre", "neveu", "cousin", "besson", "jumeau", "lejeune", "jeune", "vieux", "levieux", "joly", "jolie", "bonnet",
    "chapeau", "renard", "loup", "leloup", "mouton", "chevreau", "corbeau", "merle", "pinson", "rossignol", "caille", "poisson", "carpe", "lièvre",
    "bernard", "martin", "robin", "olivier", "laurier", "rosier", "fleury", "fleur", "lafleur", "printemps", "hiver", "noël", "dimanche", "samedi",
    "weber", "schneider", "fischer", "bauer", "richter", "wagner", "koch", "klein", "wolf", "krause", "braun", "lange", "huber", "kaiser", "vogel",
    "costa", "silva", "reis", "ferreira", "romano", "greco", "conti", "rizzo", "marino", "bianchi", "rossi",
];

/// Titles of people, after which any word is a name.
#[rustfmt::skip]
const CIVILITIES: &[&str] = &[
    "m", "mr", "mrs", "ms", "miss", "mme", "mlle", "madame", "monsieur", "mademoiselle", "dr", "docteur", "doctor", "pr", "prof", "professeur", "professor",
    "me", "maître", "sir", "lady", "frau", "herr", "señor", "señora", "sr", "sra", "signor", "signora", "sig", "dear", "cher", "chère", "bonjour", "hi", "hello",
    "salut", "hey", "thanks", "merci", "regards", "cordialement", "by", "par", "avec", "with", "from", "de",
];

/// "Garage", "SARL", "Hôtel": a word that makes a name a company's.
pub(crate) fn is_company_word(word: &str) -> bool {
    COMPANIES.contains(&word.to_lowercase().trim_matches('.'))
}

/// Legal forms, and words of trades that make a name of their own.
#[rustfmt::skip]
const COMPANIES: &[&str] = &[
    "sa", "sas", "sasu", "sarl", "eurl", "sci", "snc", "ltd", "limited", "inc", "llc", "llp", "plc", "corp", "corporation", "gmbh", "ag", "kg", "bv", "nv", "srl",
    "spa", "oy", "ab", "as", "company", "group", "groupe", "holding", "partners", "associates", "associés", "maison", "cabinet", "clinique", "hôpital",
    "hospital", "clinic", "school", "école", "lycée", "collège", "university", "université", "church", "bakery", "boulangerie", "garage", "pharmacie",
    "pharmacy", "hotel", "hôtel", "restaurant", "café", "bank", "insurance", "assurances", "mutuelle", "transports", "industries", "consulting",
];

/// Bodies known to everybody, days and feasts: nobody is their customer.
#[rustfmt::skip]
const PUBLIC: &[&str] = &[
    "académie française", "comédie-française", "collège de france", "croix-rouge", "red cross", "greenpeace", "amnesty international", "médecins sans frontières", "doctors without borders", "interpol", "europol", "nasa", "cnrs", "hydro-québec", "revenu québec", "canada revenue agency", "hmrc", "dvla", "companies house", "land registry", "onss", "onem", "underground railroad", "civil rights movement",
    "house of lords", "the house of lords", "downing street", "élysée", "matignon", "sénat", "knesset", "kremlin", "pentagon",
    "federal reserve", "the federal reserve", "european central bank", "the european central bank", "central bank", "world bank", "banque centrale",
    "banque centrale européenne", "banque mondiale", "bank of england", "banque de france", "european commission", "commission européenne",
    "european parliament", "parlement européen", "united nations", "nations unies", "onu", "otan", "nato", "oms", "who", "unesco", "unicef", "imf", "fmi",
    "oecd", "ocde", "bce", "ecb", "fed", "fda", "irs", "nhs", "cnil", "anssi", "ico", "enisa", "insee", "urssaf", "ameli", "caf", "cpam", "pôle emploi",
    "france travail", "assurance maladie", "sécurité sociale", "social security", "state department", "white house", "supreme court", "cour de cassation",
    "conseil d'état", "assemblée nationale", "house of commons", "congress", "bundestag", "ietf", "w3c", "ieee", "iso", "nist", "owasp", "cncf",
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche", "vendredi saint", "lundi de pâques", "pâques", "noël", "toussaint", "ascension",
    "pentecôte", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "good friday", "easter", "easter monday", "christmas",
    "montag", "dienstag", "mittwoch", "donnerstag", "freitag", "samstag", "sonntag", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato",
    "domenica", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "maandag", "dinsdag", "woensdag", "donderdag", "vrijdag", "zaterdag",
    "zondag", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "weihnachten", "ostern", "natale", "pasqua", "navidad",
    "thanksgiving", "black friday", "roth ira", "ira", "401k", "cse", "rtt", "ramadan", "hanukkah", "halloween", "renaissance", "middle ages", "moyen âge", "empire romain", "roman empire",
];

/// Towns whose name is also a word.
#[rustfmt::skip]
const TOWNS: &[&str] = &[
    "nice", "tours", "reading", "bath", "orange", "nancy", "lens", "vienne", "gap", "sens", "pau", "brest", "angers", "troyes", "cannes", "menton", "dole",
    "vire", "laval", "castres", "albi", "niort", "blois", "bourges", "nevers", "vichy", "rodez", "foix", "auch", "dax", "meaux", "melun", "vannes", "lille", "lyon",
    "metz", "mende", "privas", "valence", "die", "grasse", "antibes", "issy", "sète", "saintes", "cognac", "dreux", "chartres", "mobile", "boulder", "phoenix",
    "buffalo", "eugene", "aurora", "lincoln", "jackson", "chester", "derby", "sandwich", "battle", "deal", "rugby", "hull", "cork", "split", "bergen", "essen",
    "halle", "hamm", "hof", "celle", "wesel", "bari", "lecce", "como", "cologne", "cadix", "grenade", "porto", "bale", "berne", "gand", "mons", "liège", "spa", "hal",
    "london", "paris", "marseille", "toulouse", "bordeaux", "nantes", "rennes", "strasbourg", "montpellier", "dijon", "grenoble", "berlin", "madrid", "rome",
];

/// Whether a place is a single ordinary word with a capital: "Réunion".
pub(crate) fn is_plain_word(value: &str) -> bool {
    let lower = value.to_lowercase();
    value.chars().count() >= 4
        && value.chars().all(char::is_alphabetic)
        && is_ordinary(&lower)
        && !TOWNS.contains(&lower.as_str())
        && !SURNAMES.contains(&lower.as_str())
        && !is_given_name(&lower)
}

/// Whether an organisation is only a part or a body that many have: "Comité
/// Social et Économique", "Development Team", "Logistique".
pub(crate) fn is_common_body(value: &str) -> bool {
    if PUBLIC.contains(&value.to_lowercase().as_str()) {
        return true;
    }
    let words: Vec<String> = words_of(value);
    value.chars().any(char::is_alphabetic)
        && words.iter().any(|word| BODIES.contains(&word.as_str()))
        && words
            .iter()
            .all(|word| is_known(word) || BODIES.contains(&word.as_str()))
        && !words.iter().any(|word| COMPANIES.contains(&word.as_str()))
}

/// Whether what the models take for a person is a title made of ordinary
/// words: "Welcome Coffee", "Keynote". `before` is the text on its left.
pub(crate) fn is_title(value: &str, before: &str) -> bool {
    let words = words_of(value);
    let last = before
        .trim_end_matches([' ', '.', ','])
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let introduced = !last.is_empty() && CIVILITIES.contains(&last.as_str());
    !introduced
        && words.iter().all(|word| {
            is_known(word) && !is_given_name(word) && !SURNAMES.contains(&word.as_str())
        })
        // A word alone can be the surname of somebody.
        && words.len() > 1
        && words.iter().any(|word| word.chars().count() >= 4)
}

pub(crate) fn is_surname_word(word: &str) -> bool {
    SURNAMES.contains(&word)
}

/// Labels and columns whose values name things and functions, never people.
#[rustfmt::skip]
const ORDINARY_LABELS: &[&str] = &[
    "service", "services", "département", "departement", "department", "dept", "équipe", "equipe", "team", "pôle", "pole", "direction", "division",
    "poste", "fonction", "role", "rôle", "job", "job title", "position", "title", "titre", "statut", "status", "state", "état", "etat", "produit",
    "product", "product name", "item", "article", "type", "category", "catégorie", "categorie", "libellé", "libelle", "label", "désignation",
    "designation", "description", "motif", "objet", "subject", "reason", "sujet", "topic", "module", "feature", "priority", "priorité", "severity",
    "color", "colour", "couleur", "size", "taille", "unit", "unité", "currency", "devise", "language", "langue", "version", "license", "licence",
    "environment", "environnement", "env", "stage", "phase", "task", "tâche", "tache", "action", "risk", "risque", "impact", "likelihood",
    "compétence", "skill", "diplôme", "degree", "formation", "course", "cours", "matière", "spécialité", "specialty", "speciality", "métier",
    "abteilung", "departamento", "puesto", "cargo", "reparto", "mansione", "afdeling", "functie",
];

fn is_ordinary_label(label: &str) -> bool {
    let label = label
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
        .replace('_', " ");
    ORDINARY_LABELS.contains(&label.as_str())
}

/// Cells of the columns that hold no name, in CSV and Markdown tables.
pub(crate) fn ordinary_cells(text: &str) -> Vec<Range<usize>> {
    let mut cells = Vec::new();
    // Separator of the table and its columns, ordinary or not.
    let mut table: Option<(char, Vec<bool>)> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let row = line.trim_end();
        if let Some((separator, columns)) = &table {
            if row.split(*separator).count() == columns.len() {
                let mut from = start;
                for (cell, ordinary) in row.split(*separator).zip(columns) {
                    if *ordinary {
                        cells.push(from..from + cell.len());
                    }
                    from += cell.len() + separator.len_utf8();
                }
                continue;
            }
        }
        table = ['|', ';', '\t', ','].into_iter().find_map(|separator| {
            let names: Vec<&str> = row.split(separator).collect();
            let header = names.len() > 1 && names.iter().all(|name| name.trim().len() <= 40);
            let columns: Vec<bool> = names.iter().map(|name| is_ordinary_label(name)).collect();
            (header && columns.contains(&true)).then_some((separator, columns))
        });
    }
    cells
}

/// Whether a name stands in such a cell, or after such a label: `Service: RH`.
pub(crate) fn is_ordinary_cell(text: &str, range: &Range<usize>, cells: &[Range<usize>]) -> bool {
    let cell = cells.partition_point(|cell| cell.end < range.end);
    let inside = cells
        .get(cell)
        .is_some_and(|cell| cell.start <= range.start && range.end <= cell.end);
    let line = text[..range.start].rsplit('\n').next().unwrap_or_default();
    let label = line
        .trim_end_matches([' ', '"', '\'', '*', '\t'])
        .strip_suffix([':', '='])
        .map(|line| {
            line.rsplit([',', ';', '|', '{', '(', '.'])
                .next()
                .unwrap_or_default()
        });
    inside || label.is_some_and(is_ordinary_label)
}

/// Words that open or close a message, which the models take with the name.
#[rustfmt::skip]
const GREETINGS: &[&str] = &[
    "bonjour", "bonsoir", "salut", "coucou", "merhaba", "selam", "salaam", "aloha", "howdy", "yo", "ahoj", "dzień", "привет", "καλησπέρα", "καλημέρα", "cher", "chère", "chers", "chères", "hello", "hi", "hey", "dear", "thanks", "thank", "merci", "cordialement",
    "regards", "cheers", "sincerely", "hallo", "guten", "liebe", "lieber", "beste", "groet", "groeten", "gruß", "grüße", "danke", "hola", "querido", "querida",
    "gracias", "saludos", "un", "ciao", "caro", "cara", "grazie", "saluti", "olá", "oi", "caro", "abraço", "obrigado", "obrigada", "hej", "hei", "cześć",
];

/// A range without the greeting at its start, or nothing when that is all.
pub(crate) fn without_greeting(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let value = &text[range.clone()];
    let first = value
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    if first.is_empty() || !GREETINGS.contains(&first.to_lowercase().as_str()) {
        return Some(range.clone());
    }
    let rest = value[first.len()..].trim_start_matches([' ', ',', '!']);
    let rest = rest.strip_prefix("to ").unwrap_or(rest);
    // "Cara Delaney" is a name, "Cara Lucia" a greeting: both end masked.
    (!rest.is_empty()).then(|| range.end - rest.len()..range.end)
}

/// Whether a place is a room: "Salle Vercors", "Sea View Room".
pub(crate) fn is_room(value: &str, before: &str, after: &str) -> bool {
    const ROOMS: &[&str] = &[
        "room",
        "salle",
        "hall",
        "lounge",
        "auditorium",
        "amphi",
        "amphithéâtre",
        "sala",
        "saal",
        "zaal",
    ];
    let is_room = |word: &str| ROOMS.contains(&word.to_lowercase().as_str());
    let words = words_of(value);
    let previous = before.split_whitespace().next_back().unwrap_or_default();
    let next = after.split_whitespace().next().unwrap_or_default();
    let next = next.trim_matches(|c: char| !c.is_alphabetic());
    words.first().is_some_and(|word| is_room(word))
        || before.ends_with(' ') && is_room(previous)
        || (after.starts_with(' ') && is_room(next)
            || words.last().is_some_and(|word| is_room(word)))
            && words.iter().all(|word| is_known(word))
}

/// Whether a word is the adjective that ends a title: "Abdominale" after
/// "Échographie".
pub(crate) fn ends_title(value: &str, before: &str) -> bool {
    const ENDINGS: &[&str] = &[
        "ale", "ales", "aux", "ique", "iques", "aire", "aires", "elle", "elles", "ive", "ives",
        "euse", "euses", "tion", "tions", "ment", "ments", "ical", "ional",
    ];
    let lower = value.to_lowercase();
    let previous = before
        .trim_end_matches(' ')
        .rsplit(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    before.ends_with(' ')
        && value.chars().count() >= 7
        && value.chars().all(char::is_alphabetic)
        && ENDINGS.iter().any(|end| lower.ends_with(end))
        && !is_given_name(&lower)
        && previous.chars().count() > 3
        && previous.starts_with(char::is_uppercase)
        && !CIVILITIES.contains(&previous.to_lowercase().as_str())
        && !is_given_name(previous)
}

pub(crate) fn words_of(value: &str) -> Vec<String> {
    value
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn is_known(word: &str) -> bool {
    is_in_dictionary(word) || is_inflected(word)
}
