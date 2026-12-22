//! How phone numbers are written inside each country.
//!
//! Prefixes and lengths come from the national numbering plans published by
//! the ITU (<https://www.itu.int/oth/T0202.aspx?parent=T0202>), the usual
//! groups from <https://en.wikipedia.org/wiki/National_conventions_for_writing_telephone_numbers>.

/// The numbers of a country that share a way of being written.
pub(super) struct Plan {
    /// Country calling code.
    pub(super) code: &'static str,
    /// Words that announce a number of this country: its names and main cities.
    pub(super) places: &'static [&'static str],
    pub(super) lines: &'static [Line],
}

pub(super) struct Line {
    /// First digits, trunk 0 included.
    pub(super) starts: &'static [&'static str],
    /// Digits in each group, as in `02 555 12 34`: `[2, 3, 2, 2]`.
    pub(super) groups: &'static [&'static [u8]],
    /// Whether the written form is enough to tell a phone number. Otherwise a
    /// word about phones or a place of the country has to announce it.
    pub(super) alone: bool,
}

const fn alone(starts: &'static [&'static str], groups: &'static [&'static [u8]]) -> Line {
    Line {
        starts,
        groups,
        alone: true,
    }
}

const fn announced(starts: &'static [&'static str], groups: &'static [&'static [u8]]) -> Line {
    Line {
        starts,
        groups,
        alone: false,
    }
}

const AREA_2: &[&str] = &["02", "03", "04", "05", "06", "07", "08", "09"];

pub(super) const PLANS: &[Plan] = &[
    Plan {
        code: "32",
        places: &[
            "belgique",
            "belgium",
            "belgië",
            "bruxelles",
            "brussels",
            "brussel",
            "liège",
            "namur",
            "anvers",
            "antwerp",
            "antwerpen",
            "gand",
            "gent",
            "ghent",
            "charleroi",
            "mons",
            "louvain",
            "leuven",
            "bruges",
        ],
        lines: &[
            alone(
                &["045", "046", "047", "048", "049"],
                &[&[4, 2, 2, 2], &[4, 3, 3], &[4, 6]],
            ),
            alone(
                &["02", "03", "04", "09"],
                &[&[2, 3, 2, 2], &[2, 3, 4], &[2, 7]],
            ),
            alone(
                &["01", "05", "06", "07", "08"],
                &[&[3, 2, 2, 2], &[3, 3, 3], &[3, 6]],
            ),
            announced(&["0"], &[&[9], &[10]]),
        ],
    },
    Plan {
        code: "352",
        places: &[
            "luxembourg",
            "luxemburg",
            "lëtzebuerg",
            "esch",
            "differdange",
            "dudelange",
        ],
        lines: &[
            announced(
                &["621", "628", "651", "661", "671", "681", "691"],
                &[&[3, 3, 3], &[3, 2, 2, 2], &[3, 6], &[9]],
            ),
            announced(
                &["2", "3", "4", "5", "7", "8", "9"],
                &[
                    &[2, 2, 2, 2],
                    &[2, 2, 2],
                    &[4, 4],
                    &[2, 2, 2, 1],
                    &[2, 2, 2, 2, 2],
                    &[8],
                    &[6],
                ],
            ),
        ],
    },
    Plan {
        code: "41",
        places: &[
            "suisse",
            "switzerland",
            "schweiz",
            "svizzera",
            "genève",
            "geneva",
            "genf",
            "lausanne",
            "zurich",
            "zürich",
            "berne",
            "bern",
            "bâle",
            "basel",
            "fribourg",
            "neuchâtel",
            "sion",
            "lugano",
        ],
        lines: &[
            alone(
                &["02", "03", "04", "05", "06", "07", "08", "09"],
                &[&[3, 3, 2, 2], &[3, 3, 4]],
            ),
            announced(&["0"], &[&[10], &[3, 7]]),
        ],
    },
    Plan {
        code: "377",
        places: &["monaco", "monte-carlo", "monte carlo"],
        lines: &[announced(
            &["9", "4", "6"],
            &[
                &[2, 2, 2, 2],
                &[8],
                &[2, 2, 2, 2, 1],
                &[4, 4],
                &[1, 2, 2, 2, 2],
            ],
        )],
    },
    Plan {
        code: "212",
        places: &[
            "maroc",
            "morocco",
            "casablanca",
            "rabat",
            "marrakech",
            "fès",
            "tanger",
            "agadir",
            "meknès",
            "oujda",
        ],
        lines: &[alone(
            &["05", "06", "07", "08"],
            &[&[4, 2, 2, 2], &[4, 3, 3], &[4, 6], &[3, 3, 2, 2]],
        )],
    },
    Plan {
        code: "213",
        places: &[
            "algérie",
            "algeria",
            "alger",
            "algiers",
            "oran",
            "constantine",
            "annaba",
        ],
        lines: &[
            alone(&["05", "06", "07"], &[&[4, 2, 2, 2], &[4, 3, 3], &[4, 6]]),
            alone(&["02", "03", "04"], &[&[3, 2, 2, 2], &[3, 3, 3], &[3, 6]]),
        ],
    },
    Plan {
        code: "216",
        places: &[
            "tunisie", "tunisia", "tunis", "sfax", "sousse", "bizerte", "ariana",
        ],
        lines: &[announced(
            &["2", "3", "4", "5", "7", "9"],
            &[&[2, 3, 3], &[2, 2, 2, 2], &[8], &[2, 6]],
        )],
    },
    Plan {
        code: "221",
        places: &[
            "sénégal",
            "senegal",
            "dakar",
            "thiès",
            "saint-louis",
            "ziguinchor",
            "kaolack",
        ],
        lines: &[
            alone(
                &["33", "70", "71", "75", "76", "77", "78"],
                &[&[2, 3, 2, 2]],
            ),
            announced(
                &["33", "70", "71", "75", "76", "77", "78"],
                &[&[9], &[2, 3, 4], &[3, 2, 2, 2], &[2, 7]],
            ),
        ],
    },
    Plan {
        code: "225",
        places: &[
            "côte d'ivoire",
            "cote d'ivoire",
            "ivory coast",
            "abidjan",
            "bouaké",
            "yamoussoukro",
        ],
        lines: &[alone(
            &["01", "05", "07", "21", "25", "27"],
            &[&[2, 2, 2, 2, 2]],
        )],
    },
    Plan {
        code: "237",
        places: &[
            "cameroun",
            "cameroon",
            "douala",
            "yaoundé",
            "yaounde",
            "bafoussam",
            "garoua",
        ],
        lines: &[
            alone(&["2", "6"], &[&[1, 2, 2, 2, 2]]),
            alone(
                &[
                    "222", "233", "242", "243", "62", "65", "66", "67", "68", "69",
                ],
                &[&[3, 2, 2, 2]],
            ),
            announced(&["2", "6"], &[&[3, 3, 3], &[9], &[3, 6]]),
        ],
    },
    Plan {
        code: "44",
        places: &[
            "uk",
            "united kingdom",
            "england",
            "scotland",
            "wales",
            "london",
            "londres",
            "manchester",
            "birmingham",
            "leeds",
            "glasgow",
            "edinburgh",
            "cardiff",
            "belfast",
            "bristol",
            "liverpool",
        ],
        lines: &[
            alone(
                &["07"],
                &[
                    &[5, 6],
                    &[5, 3, 3],
                    &[11],
                    &[4, 3, 4],
                    &[4, 4, 3],
                    &[3, 4, 4],
                    &[5, 2, 2, 2],
                ],
            ),
            alone(
                &["01", "02", "03", "08"],
                &[
                    &[3, 4, 4],
                    &[4, 3, 4],
                    &[5, 6],
                    &[5, 3, 3],
                    &[5, 5],
                    &[5, 4, 2],
                ],
            ),
            announced(&["01", "02", "03", "08"], &[&[11], &[3, 8], &[4, 7], &[10]]),
        ],
    },
    Plan {
        code: "353",
        places: &[
            "ireland",
            "irlande",
            "dublin",
            "cork",
            "galway",
            "limerick",
            "waterford",
        ],
        lines: &[
            alone(
                &["08", "02", "04", "05", "06", "07", "09"],
                &[&[3, 3, 4], &[3, 7], &[3, 3, 3], &[3, 2, 5], &[3, 5]],
            ),
            alone(&["01"], &[&[2, 3, 4], &[2, 7]]),
            announced(&["0"], &[&[9], &[10]]),
        ],
    },
    Plan {
        code: "1",
        places: &[
            "canada",
            "québec",
            "quebec",
            "montréal",
            "montreal",
            "toronto",
            "ottawa",
            "vancouver",
            "calgary",
            "usa",
            "us",
            "united states",
            "états-unis",
            "new york",
            "boston",
            "chicago",
            "los angeles",
            "san francisco",
            "houston",
            "miami",
            "seattle",
            "dallas",
        ],
        lines: &[
            alone(
                &["12", "13", "14", "15", "16", "17", "18", "19"],
                &[&[1, 3, 3, 4]],
            ),
            announced(
                &["2", "3", "4", "5", "6", "7", "8", "9"],
                &[&[10], &[3, 3, 4], &[3, 7], &[3, 4]],
            ),
            announced(&["12", "13", "14", "15", "16", "17", "18", "19"], &[&[11]]),
        ],
    },
    Plan {
        code: "61",
        places: &[
            "australia",
            "australie",
            "sydney",
            "melbourne",
            "brisbane",
            "perth",
            "adelaide",
            "canberra",
            "hobart",
            "darwin",
        ],
        lines: &[
            alone(&["04", "05"], &[&[4, 3, 3], &[4, 6], &[3, 3, 4]]),
            alone(&["02", "03", "07", "08"], &[&[2, 4, 4], &[2, 8]]),
            announced(&["13", "18"], &[&[4, 3, 3], &[2, 2, 2]]),
            announced(&["0"], &[&[10]]),
        ],
    },
    Plan {
        code: "64",
        places: &[
            "new zealand",
            "nouvelle-zélande",
            "auckland",
            "wellington",
            "christchurch",
            "hamilton",
            "dunedin",
            "tauranga",
        ],
        lines: &[
            alone(
                &["02"],
                &[
                    &[3, 3, 4],
                    &[3, 3, 3],
                    &[3, 4, 4],
                    &[3, 4, 3],
                    &[3, 6],
                    &[3, 7],
                ],
            ),
            alone(&["03", "04", "06", "07", "09"], &[&[2, 3, 4], &[2, 7]]),
            announced(&["0"], &[&[9], &[10], &[11]]),
        ],
    },
    Plan {
        code: "27",
        places: &[
            "south africa",
            "afrique du sud",
            "johannesburg",
            "cape town",
            "durban",
            "pretoria",
            "sandton",
            "gqeberha",
        ],
        lines: &[alone(
            &["01", "02", "03", "04", "05", "06", "07", "08"],
            &[&[3, 3, 4], &[3, 7], &[3, 4, 3]],
        )],
    },
    Plan {
        code: "91",
        places: &[
            "india",
            "inde",
            "mumbai",
            "bombay",
            "delhi",
            "bangalore",
            "bengaluru",
            "chennai",
            "hyderabad",
            "kolkata",
            "pune",
            "ahmedabad",
            "jaipur",
        ],
        lines: &[
            alone(&["6", "7", "8", "9"], &[&[5, 5]]),
            alone(
                &["01", "02", "03", "04", "05", "06", "07", "08"],
                &[&[3, 4, 4], &[3, 8], &[4, 7], &[4, 3, 4], &[5, 6]],
            ),
            alone(&["06", "07", "08", "09"], &[&[1, 5, 5], &[6, 5]]),
            announced(
                &["6", "7", "8", "9"],
                &[&[10], &[4, 3, 3], &[3, 3, 4], &[4, 6]],
            ),
            announced(&["0"], &[&[11]]),
        ],
    },
    Plan {
        code: "65",
        places: &["singapore", "singapour", "jurong", "tampines"],
        lines: &[announced(&["3", "6", "8", "9"], &[&[4, 4], &[8]])],
    },
    // Second tier: only what a leading 0 or the usual groups make plain.
    Plan {
        code: "81",
        places: &["japan", "japon", "tokyo", "osaka", "kyoto", "日本", "東京"],
        lines: &[
            alone(&["05", "07", "08", "09"], &[&[3, 4, 4]]),
            alone(AREA_2, &[&[2, 4, 4], &[3, 3, 4], &[4, 2, 4], &[4, 3, 3]]),
            announced(&["0"], &[&[10], &[11]]),
        ],
    },
    Plan {
        code: "82",
        places: &["south korea", "corée", "korea", "seoul", "séoul", "busan"],
        lines: &[
            alone(&["01"], &[&[3, 4, 4], &[3, 3, 4]]),
            alone(
                &["02", "03", "04", "05", "06"],
                &[&[2, 4, 4], &[2, 3, 4], &[3, 3, 4], &[3, 4, 4]],
            ),
        ],
    },
    Plan {
        code: "971",
        places: &[
            "dubai",
            "dubaï",
            "abu dhabi",
            "sharjah",
            "emirates",
            "émirats",
        ],
        lines: &[
            alone(&["05"], &[&[3, 3, 4], &[3, 7], &[3, 3, 2, 2]]),
            alone(
                &["02", "03", "04", "06", "07", "09"],
                &[&[2, 3, 4], &[2, 7]],
            ),
        ],
    },
    Plan {
        code: "49",
        places: &[
            "deutschland",
            "germany",
            "allemagne",
            "berlin",
            "hamburg",
            "münchen",
            "köln",
        ],
        lines: &[
            alone(
                AREA_2,
                &[
                    &[4, 7],
                    &[4, 8],
                    &[3, 8],
                    &[3, 7],
                    &[4, 3, 4],
                    &[4, 4, 4],
                    &[3, 3, 4],
                    &[5, 6],
                ],
            ),
            alone(
                &["01"],
                &[&[4, 7], &[4, 8], &[4, 3, 4], &[4, 4, 4], &[4, 3, 2, 2]],
            ),
        ],
    },
    Plan {
        code: "31",
        places: &[
            "nederland",
            "netherlands",
            "pays-bas",
            "amsterdam",
            "rotterdam",
            "utrecht",
        ],
        lines: &[alone(
            AREA_2,
            &[
                &[2, 8],
                &[3, 7],
                &[3, 3, 4],
                &[3, 3, 2, 2],
                &[4, 6],
                &[2, 4, 4],
            ],
        )],
    },
    Plan {
        code: "351",
        places: &["portugal", "lisboa", "lisbon", "lisbonne", "porto"],
        lines: &[announced(
            &["91", "92", "93", "96", "2"],
            &[&[3, 3, 3], &[2, 3, 4], &[9]],
        )],
    },
    Plan {
        code: "55",
        places: &[
            "brasil",
            "brazil",
            "brésil",
            "são paulo",
            "rio de janeiro",
            "brasília",
        ],
        lines: &[announced(
            &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
            &[&[2, 5, 4], &[2, 4, 4], &[5, 4], &[11]],
        )],
    },
    Plan {
        code: "52",
        places: &["méxico", "mexico", "mexique", "guadalajara", "monterrey"],
        lines: &[announced(
            &["2", "3", "4", "5", "6", "7", "8", "9"],
            &[&[2, 4, 4], &[3, 3, 4], &[2, 2, 2, 2, 2], &[10]],
        )],
    },
    Plan {
        code: "90",
        places: &["turkey", "türkiye", "turquie", "istanbul", "ankara"],
        lines: &[announced(
            &["05", "02", "03", "04", "5"],
            &[&[4, 3, 2, 2], &[4, 3, 4], &[3, 3, 2, 2], &[11]],
        )],
    },
    Plan {
        code: "47",
        places: &["norge", "norway", "norvège", "oslo", "bergen"],
        lines: &[announced(
            &["2", "3", "4", "5", "6", "7", "9"],
            &[&[3, 2, 3], &[2, 2, 2, 2], &[8]],
        )],
    },
    Plan {
        code: "45",
        places: &[
            "danmark",
            "denmark",
            "danemark",
            "københavn",
            "copenhagen",
            "copenhague",
        ],
        lines: &[announced(
            &["2", "3", "4", "5", "6", "7", "8", "9"],
            &[&[2, 2, 2, 2], &[4, 4], &[8]],
        )],
    },
    Plan {
        code: "46",
        places: &[
            "sverige",
            "sweden",
            "suède",
            "stockholm",
            "göteborg",
            "malmö",
        ],
        lines: &[announced(
            &["07", "08", "03", "04"],
            &[&[3, 3, 2, 2], &[3, 3, 4], &[2, 3, 3, 2], &[10]],
        )],
    },
    Plan {
        code: "48",
        places: &[
            "polska", "poland", "pologne", "warszawa", "warsaw", "varsovie", "kraków",
        ],
        lines: &[announced(
            &["4", "5", "6", "7", "8", "2", "3"],
            &[&[3, 3, 3], &[2, 3, 2, 2], &[9]],
        )],
    },
    Plan {
        code: "34",
        places: &[
            "españa",
            "spain",
            "espagne",
            "madrid",
            "barcelona",
            "barcelone",
            "valencia",
            "sevilla",
        ],
        lines: &[announced(
            &["6", "7", "8", "9"],
            &[&[3, 3, 3], &[3, 2, 2, 2], &[9]],
        )],
    },
    Plan {
        code: "39",
        places: &[
            "italia", "italy", "italie", "roma", "rome", "milano", "milan", "torino", "napoli",
        ],
        lines: &[announced(
            &["3", "0"],
            &[&[3, 3, 4], &[3, 7], &[2, 4, 4], &[2, 8], &[10]],
        )],
    },
    Plan {
        code: "56",
        places: &["chile", "chili", "santiago"],
        lines: &[announced(&["9", "2"], &[&[1, 4, 4], &[9]])],
    },
    Plan {
        code: "57",
        places: &["colombia", "colombie", "bogotá", "medellín"],
        lines: &[announced(&["3", "60"], &[&[3, 3, 4], &[10]])],
    },
    Plan {
        code: "54",
        places: &["argentina", "argentine", "buenos aires", "córdoba"],
        lines: &[announced(
            &["11", "15", "2", "3"],
            &[&[2, 4, 4], &[3, 3, 4], &[10]],
        )],
    },
    Plan {
        code: "86",
        places: &["china", "chine", "beijing", "shanghai", "pékin", "中国"],
        lines: &[announced(
            &["13", "14", "15", "16", "17", "18", "19"],
            &[&[3, 4, 4], &[11]],
        )],
    },
    Plan {
        code: "972",
        places: &["israel", "israël", "tel aviv", "haifa"],
        lines: &[announced(
            &["05", "02", "03", "04", "07"],
            &[&[3, 3, 4], &[3, 7], &[2, 3, 4], &[2, 7]],
        )],
    },
    Plan {
        code: "966",
        places: &["saudi", "saoudite", "riyadh", "riyad", "jeddah"],
        lines: &[announced(&["05", "01"], &[&[3, 3, 4], &[10]])],
    },
    Plan {
        code: "30",
        places: &["greece", "grèce", "athens", "athènes", "ελλάδα"],
        lines: &[announced(&["69", "2"], &[&[3, 3, 4], &[3, 7], &[10]])],
    },
    Plan {
        code: "43",
        places: &[
            "österreich",
            "austria",
            "autriche",
            "wien",
            "vienna",
            "vienne",
            "graz",
        ],
        lines: &[announced(
            &["06", "01"],
            &[&[4, 3, 4], &[4, 7], &[4, 6], &[2, 3, 4]],
        )],
    },
];
