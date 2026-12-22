"""Builds the lists of given names, surnames, towns and public names of tv-engine.

    python build.py WORK_DIRECTORY OUTPUT_DIRECTORY

Sources, the first two CC0 1.0 (public domain): Wikidata, read from its query
service, and https://github.com/sigpwned/popular-names-by-country-dataset. Then
the surnames of the 2010 census of the United States (public domain) and the
"Fichier des noms de famille" of INSEE (Licence Ouverte 2.0). The answers
are kept in WORK_DIRECTORY, so that the lists can be built again without the
network. Names are written in lowercase without accents: `crate::lexicon`
folds the words of a text the same way.
"""

import csv
import pathlib
import re
import subprocess
import sys
import time
import unicodedata
import zipfile

SERVICE = "https://query.wikidata.org/sparql"
POPULAR = "https://raw.githubusercontent.com/sigpwned/popular-names-by-country-dataset/main/"
GIVEN = ["Q12308941", "Q11879590", "Q3409032", "Q202444"]
FAMILY = ["Q101352"]
TOWNS = ["Q515", "Q1549591", "Q484170", "Q15284", "Q42744322", "Q1093829", "Q3957", "Q747074", "Q2074737", "Q494721", "Q1749269", "Q1637706", "Q200250", "Q5119", "Q1070990", "Q13217644", "Q2264924", "Q702492"]
LARGE = 200_000
SMALLER = 100_000
# Kinds of things that everybody knows, with the number of encyclopedias that describe them at least.
PUBLIC = {
    "Q4830453": 40, "Q6881511": 40, "Q891723": 35, "Q778575": 30, "Q219577": 25, "Q431289": 25, "Q507619": 30, "Q786820": 45, "Q10429667": 30,
    "Q22687": 35, "Q2143354": 20, "Q46970": 40, "Q249556": 25, "Q2401749": 20, "Q1941618": 20, "Q18043413": 18, "Q18534542": 10, "Q1618899": 22,
    "Q1058914": 12, "Q1254596": 15, "Q166142": 25, "Q620615": 25, "Q15590336": 20, "Q35127": 45, "Q193424": 35, "Q3220391": 40, "Q7397": 45,
    "Q341": 30, "Q218616": 30, "Q131669": 30, "Q271680": 15, "Q9135": 35, "Q9143": 45, "Q18388277": 40, "Q7889": 50,
    "Q215380": 45, "Q5741069": 45, "Q9212979": 40, "Q42998": 25, "Q476028": 50, "Q11032": 30, "Q1110794": 30, "Q41298": 40, "Q1616075": 40,
    "Q1126006": 30, "Q2001305": 30, "Q33506": 15, "Q207694": 15, "Q17431399": 15, "Q483110": 20, "Q1154710": 20, "Q1631129": 8,
    "Q18509232": 8, "Q24354": 15, "Q22698": 20, "Q2416723": 12, "Q200764": 8, "Q4989906": 25, "Q15075508": 15, "Q43229": 60, "Q484652": 60, "Q79913": 45, "Q783794": 40, "Q327333": 40, "Q7278": 60,
}
# Films and their characters. People have these names too: kept with the people of the past.
FICTION = {"Q15632617": 40, "Q15711870": 35, "Q15773347": 30, "Q11424": 70}
REGIONS = ["Q6465", "Q36784", "Q35657", "Q11828004", "Q1221156", "Q16110", "Q10742", "Q162620", "Q23058", "Q83116", "Q180673", "Q769603", "Q15089", "Q5852411", "Q134390", "Q5098", "Q261543", "Q12443800"]
# Towns by their people, then land and buildings by the encyclopedias that describe them.
PEOPLED = {"Q484170": 10_000, "Q3957": 10_000, "Q515": 10_000, "Q70208": 10_000, "Q2074737": 15_000, "Q747074": 15_000, "Q42744322": 15_000, "Q493522": 15_000, "Q2039348": 20_000, "Q13217644": 20_000, "Q925381": 20_000, "Q1093829": 25_000}
LAND = {"Q4022": 25, "Q1061151": 12, "Q46831": 20, "Q23413": 20, "Q751876": 12, "Q23442": 35, "Q23397": 30, "Q46169": 20, "Q39816": 12, "Q40080": 12, "Q160742": 20, "Q2977": 25, "Q36784": 12, "Q149621": 25, "Q123705": 20, "Q8502": 30, "Q93352": 12}
KIND_OF_LAND = re.compile(r"^(?:château|castle|massif|forêt|parc national|parc naturel régional|parc|lac|lake|île|isle|mont|mount|vallée|abbaye|fort|rivière|palais|gorges|cathédrale|côte|river) (?:de la |de l'|du |des |de |d'|of )?(.{4,})$|^(.{4,}) (?:castle|national park|river|valley|island|mountains|abbey|lake)$")
LEGAL = re.compile(r"[ ,]+(inc\.?|corporation|corp\.?|ltd\.?|plc|s\.?a\.?|se|ag|n\.v\.|llc|company|co\.|group|f\.?c\.?|a\.?f\.?c\.?|cf)$")
CENSUS = "https://www2.census.gov/topics/genealogy/2010surnames/names.zip"
INSEE = "https://www.insee.fr/fr/statistiques/fichier/3536630/noms2008nat_txt.zip"
# People who have a surname, under which it is left out.
CENSUS_LEAST, INSEE_LEAST = 1000, 500
CUT = "java."
LANGUAGES = "'en','fr','de','es','it','pt','nl','mul'"

# Short words that are names somewhere, and grammar in every sentence.
GRAMMAR = set("""a the and or but if than that then this there they he she it we you our his her him who
what when where why how with from into over after before any are as at be been both by can do does done each few for had
has have here in is just may might more most must my no nor not now of off on once only other out own same shall so some
such to too until up very was were will would yes yet all le la les un une des du de et ou mais donc ni car que qui quoi
ce cet cette ces son sa ses mon ma mes ton ta tes nos vos leur elle elles il ils je tu nous vous se en au aux par pour
sur sous avec sans dans chez vers entre pas plus bien tout tous est sont avoir ont fait comme si oui non quand alors
aussi el los las una unos pero como para con sin der die das ein eine und oder aber mit von zu im am ist nicht""".split())


def fetch(arguments, target, starts):
    for _ in range(3):
        if target.exists() and target.read_text().startswith(starts) and CUT not in target.read_text():
            return target
        command = ["curl", "-sfL", "--max-time", "75", "-o", str(target), *arguments]
        subprocess.run(command, check=False)
        time.sleep(2)
    if not target.exists() or not target.read_text().startswith(starts):
        sys.exit(f"no answer for {target.name}")
    # After a minute the service stops and writes the error behind the rows.
    print("incomplete:", target.name)
    rows = target.read_text().split(CUT)[0].splitlines()[:-2]
    target.write_text("\n".join(rows) + "\n")
    return target


def query(work, name, text):
    arguments = [SERVICE, "-H", "Accept: text/csv", "-H", "User-Agent: name-list-builder/1.0", "--data-urlencode", f"query={text}"]
    with fetch(arguments, work / name, ("l", "c")).open() as rows:
        return list(csv.reader(rows))[1:]


def fold(name):
    name = unicodedata.normalize("NFD", name.lower())
    name = "".join(c for c in name if not unicodedata.combining(c))
    for letter, plain in {"ø": "o", "ł": "l", "đ": "d", "ı": "i", "ß": "ss", "æ": "ae", "œ": "oe", "’": "'", "ð": "d", "þ": "th"}.items():
        name = name.replace(letter, plain)
    return name


def words(names, least):
    folded = {part for name in names for part in fold(name).split()}
    plain = {n for n in folded if len(n) >= least and n.replace("-", "").replace("'", "").isascii() and n.replace("-", "").replace("'", "").isalpha()}
    return sorted(plain - GRAMMAR)


def labels(work, kinds):
    """Names with at least one page about them. One query for each number of
    pages: the service cuts any answer that takes it more than a minute."""
    found = set()
    for kind in kinds:
        for name, pages in {"1": "1", "2": "2", "3": "3", "more": "?s. FILTER(?s>3)"}.items():
            text = f"SELECT ?l WHERE {{ ?x wikibase:sitelinks {pages} . ?x wdt:P31 wd:{kind}; rdfs:label ?l. FILTER(LANG(?l) IN ('en','mul')) }}"
            found |= {row[0] for row in query(work, f"{kind}-{name}.csv", text) if row}
    return found


def popular(work, file):
    with fetch([POPULAR + file], work / file, "\ufeff").open(encoding="utf-8-sig") as rows:
        return {row["Romanized Name"] for row in csv.DictReader(rows)}


def counted(work, address, member, separator):
    """Rows of a table published as an archive, without its titles."""
    archive = work / address.rsplit("/", 1)[1]
    if not archive.exists():
        subprocess.run(["curl", "-sfL", "--max-time", "120", "-o", str(archive), address], check=True)
    with zipfile.ZipFile(archive) as files:
        rows = files.read(member).decode("utf-8", "replace").splitlines()[1:]
    return [row.split(separator) for row in rows]


def surnames(work):
    american = counted(work, CENSUS, "Names_2010Census.csv", ",")
    french = counted(work, INSEE, "noms2008nat_txt.txt", "\t")
    found = {row[0] for row in american if int(row[2]) >= CENSUS_LEAST and not row[0].startswith("ALL OTHER")}
    return found | {row[0] for row in french if sum(map(int, row[1:])) >= INSEE_LEAST and "AUTRES" not in row[0]}


def towns(work, least, most=float("inf")):
    people = {}
    for kind in TOWNS:
        text = f"SELECT ?c ?p WHERE {{ ?c wdt:P31 wd:{kind}; wdt:P1082 ?p. FILTER(?p>=100000) }}"
        for town, count in query(work, f"{kind}-towns.csv", text):
            town = town.rsplit("/", 1)[1]
            people[town] = max(people.get(town, 0), float(count))
    large = sorted(town for town, count in people.items() if least <= count < most)
    names = set()
    for start in range(0, len(large), 400):
        values = " ".join(f"wd:{town}" for town in large[start : start + 400])
        text = f"SELECT ?l WHERE {{ VALUES ?c {{ {values} }} ?c rdfs:label ?l. FILTER(LANG(?l) IN ({LANGUAGES})) }}"
        names |= {row[0].lower() for row in query(work, f"labels-{least}-{start}.csv", text) if row}
    return sorted(name for name in names if 3 <= len(name) <= 30 and not any(c.isdigit() or c in ",()" for c in name))


def described(work, name, what, languages):
    """Names of what many encyclopedias describe, in lowercase."""
    text = f"SELECT DISTINCT ?l WHERE {{ {what} rdfs:label ?l. FILTER(LANG(?l) IN ({languages})) }}"
    names = {row[0].strip().lower().replace("’", "'") for row in query(work, f"{name}.csv", text) if row}
    return {name for name in names if 2 <= len(name) <= 40 and any(map(str.isalpha, name)) and not re.search(r"[(),]|^q\d+$", name)}


def public(work):
    found = set()
    for kind, least in PUBLIC.items():
        found |= described(work, f"public-{kind}", f"?x wdt:P31 wd:{kind}; wikibase:sitelinks ?s. FILTER(?s>={least}) ?x", "'en','fr','mul'")
    return sorted(found | {LEGAL.sub("", name) for name in found if len(LEGAL.sub("", name)) >= 4})


def regions(work, people):
    found = set()
    for kind in REGIONS:
        found |= described(work, f"region-{kind}", f"?x wdt:P31 wd:{kind}; wikibase:sitelinks ?s. FILTER(?s>=25) ?x", LANGUAGES)
    return sorted(name for name in found if len(name) >= 5 and fold(name) not in people and not any(map(str.isdigit, name)))


def places(work, known):
    """What the maps of every traveller show, although it may be somebody's name too."""
    found = set()
    for kind, least in PEOPLED.items():
        found |= described(work, f"peopled-{kind}", f"?x wdt:P31 wd:{kind}; wdt:P1082 ?p. FILTER(?p>={least}) ?x", "'en','fr'")
    for kind, least in LAND.items():
        found |= described(work, f"land-{kind}", f"?x wdt:P31 wd:{kind}; wikibase:sitelinks ?s. FILTER(?s>={least}) ?x", "'en','fr','mul'")
    for least, width in [*((n, 5) for n in range(60, 150, 5)), (150, 250)]:
        pages = " ".join(map(str, range(least, least + width)))
        found |= described(work, f"mapped-{least}", f"VALUES ?s {{ {pages} }} ?x wikibase:sitelinks ?s; wdt:P625 ?d;", "'en','fr'")
    found |= {part[1] or part[2] for part in map(KIND_OF_LAND.match, found) if part}
    return sorted(name for name in found if len(name) >= 3 and name not in known and not any(map(str.isdigit, name)))


def past(work):
    """People, by the number of encyclopedias that describe them: thirty for the dead, sixty for the living."""
    found = set()
    for least, width in [*((n, 1) for n in range(30, 50)), *((n, 5) for n in range(50, 150, 5)), (150, 50), (200, 50), (250, 50)]:
        pages = " ".join(map(str, range(least, least + width)))
        found |= described(work, f"past-{least}", f"VALUES ?s {{ {pages} }} ?x wikibase:sitelinks ?s; wdt:P31 wd:Q5; wdt:P570 ?d;", "'en','fr','mul'")
        if least >= 60:
            alive = "FILTER NOT EXISTS { ?x wdt:P570 ?d } ?x"
            found |= described(work, f"living-{least}", f"VALUES ?s {{ {pages} }} ?x wikibase:sitelinks ?s; wdt:P31 wd:Q5. {alive}", "'en','fr','mul'")
    for kind, least in FICTION.items():
        names = described(work, f"fiction-{kind}", f"?x wdt:P31 wd:{kind}; wikibase:sitelinks ?s. FILTER(?s>={least}) ?x", "'en','fr','mul'")
        found |= {name for name in names if " " in name}
    return sorted(name for name in found if " " in name and not any(map(str.isdigit, name)))


# Singers, rappers, DJs and musicians by occupation, bands by kind: five encyclopedias at least.
PERFORMERS = {"Q2252262": "rap", "Q177220": "singer", "Q130857": "dj", "Q639669": "musician"}
BANDS = {"Q215380": "group", "Q5741069": "rock", "Q9212979": "duo"}
# Songs, singles and albums: ten encyclopedias at least.
WORKS = {"Q134556": "single", "Q7366": "song", "Q482994": "album"}


def pages(least):
    """Small answers: one number of encyclopedias at a time, then ranges. The
    service cuts any answer that takes it more than a minute."""
    return [*((str(n), f"FILTER(?s = {n})") for n in range(least, 16)), ("16-20", "FILTER(?s >= 16 && ?s <= 20)"),
            ("21-30", "FILTER(?s >= 21 && ?s <= 30)"), ("31-50", "FILTER(?s >= 31 && ?s <= 50)"), ("51-", "FILTER(?s >= 51)")]


def known_by(work, kinds, prop, least):
    found = set()
    for kind, name in kinds.items():
        for label, test in pages(least):
            found |= described(work, f"{name}-{label}", f"?x {prop} wd:{kind} . ?x wikibase:sitelinks ?s . {test} ?x", "'en','fr'")
    return found


def artists(work):
    """Read only where a text speaks of music (`crate::music`)."""
    return sorted(known_by(work, PERFORMERS, "wdt:P106", 5) | known_by(work, BANDS, "wdt:P31", 5))


def titles(work):
    return sorted(known_by(work, WORKS, "wdt:P31", 10))


def main():
    work, out = map(pathlib.Path, sys.argv[1:])
    work.mkdir(exist_ok=True)
    given = labels(work, GIVEN) | popular(work, "common-forenames-by-country.csv")
    family = labels(work, FAMILY) | popular(work, "common-surnames-by-country.csv") | surnames(work)
    large, people = towns(work, LARGE), {*words(given, 2), *words(family, 2)}
    # A smaller town that is somebody's name too is left out: "Tyler", "Savannah".
    smaller = [town for town in towns(work, SMALLER, LARGE) if len(town) >= 5 and fold(town) not in people and town not in large]
    lists = {"names-given.txt": words(given, 2), "names-family.txt": words(family, 2), "towns.txt": large, "towns-smaller.txt": smaller}
    lists |= {"public-names.txt": public(work), "regions.txt": regions(work, people), "public-people.txt": past(work)}
    lists["places.txt"] = places(work, {*large, *smaller, *lists["regions.txt"]})
    lists["artists.txt"] = artists(work)
    lists["titles.txt"] = titles(work)
    for file, names in lists.items():
        (out / file).write_text("\n".join(names) + "\n")
        print(file, len(names))


main()
