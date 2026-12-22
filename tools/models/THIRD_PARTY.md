# Models shipped with the engine

These files must be listed, with this text, wherever the models are distributed, the container image included. Revisions and checksums are in `crates/tv-engine/models.json`.

| Model | Author | Licence | Used by |
|---|---|---|---|
| [rampart](https://huggingface.co/nationaldesignstudio/rampart) | National Design Studio | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) | every level |
| [ner-multilingual](https://huggingface.co/openmasq/ner-multilingual) | openmasq | Apache-2.0 | every level |
| [eu-pii-anonimization-multilang-v3](https://huggingface.co/bardsai/eu-pii-anonimization-multilang-v3) | bards.ai | Apache-2.0 | every level but `light` |

rampart is distributed without modification: it is the quantised file published by its author.

ONNX Runtime (MIT) is linked statically. Its library is downloaded by the `ort-sys` build script when the crate is compiled.

## Data

`crates/tv-engine/src/words.txt` is a list of words counted in extracts of [FineWeb](https://huggingface.co/datasets/HuggingFaceFW/fineweb) (revision `9bb295ddab0e05d785b879661af7260fed5140fc`, English) and [FineWeb-2](https://huggingface.co/datasets/HuggingFaceFW/fineweb-2) (revision `af9c13333eb981300149d5ca60a8e9d659b276b9`, French) by Hugging Face, [ODC-By 1.0](https://opendatacommons.org/licenses/by/1-0/). `tools/models/words/build.py` builds it.

`crates/tv-engine/src/words-en.txt` holds rarer English words from [SCOWL](http://wordlist.sourceforge.net/) by Kevin Atkinson. Its notice is in `crates/tv-engine/src/words-en.LICENSE` and must be distributed with it.

`names-given.txt`, `names-family.txt` and `towns.txt`, in the same folder, are lists of words without any person behind them. They are built by `tools/models/names/build.py` from [Wikidata](https://www.wikidata.org/) (CC0 1.0) and from the [popular names by country dataset](https://github.com/sigpwned/popular-names-by-country-dataset) (CC0 1.0). Surnames also come from the [2010 census of the United States](https://www.census.gov/topics/population/genealogy/data/2010_surnames.html) (public domain, names of 1 000 people or more) and from the [Fichier des noms de famille, 1891 to 2000](https://www.insee.fr/fr/statistiques/3536630) of INSEE ([Licence Ouverte 2.0](https://www.etalab.gouv.fr/licence-ouverte-open-licence/), names given at 500 births or more). The query service of Wikidata cuts long answers, so a new run gives slightly different lists of names.

`towns-smaller.txt`, `places.txt`, `regions.txt`, `public-names.txt` and `public-people.txt`, in the same folder and built by the same script, come from Wikidata only: CC0 1.0, public domain, no attribution required. They were read on 19 December 2026. They hold labels without any other data: towns from 100 000 to 200 000 people that are nobody's name, regions, companies and works that many encyclopedias describe, and towns from 10 000 people, land and buildings on every map, and people described by at least thirty encyclopedias (sixty when they are alive), with characters of films: public figures only. A name of these lists is left readable only where the sentence does not speak of business (`generic::is_private`), and a place of `places.txt` only where the text names nobody (`harmless::drop_lone_places`).

`artists.txt` and `titles.txt`, in the same folder and built by the same script, come from Wikidata only (CC0 1.0, public domain, no attribution required), read on 21 December 2026. `artists.txt` holds the labels of rappers, singers, DJs and musicians (by occupation) and of bands and duos (by kind) that five encyclopedias or more describe; `titles.txt` those of songs, singles and albums that ten or more describe. The query service cuts long answers, so the lists are partial where one query took more than a minute (counted in `progress/engine.md`). A name of these lists is left readable only in a text about music, or a title before its artist, and where the sentence does not speak of business (`music::is_artist`, `music::is_title`).
