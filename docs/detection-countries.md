# Detection by country

What the engine recognises outside France, and what it needs to do so. "Alone" means that the written form is enough. "Announced" means that a word such as "SIN", "matricule" or "sort code" has to stand before the value, with up to four words between them. An announced number is masked even when its checksum is wrong.

## Phones

One mechanism, `crates/tv-engine/src/world/phones.rs`, compares groups of digits with the ways each country writes its numbers (`plans.rs`). International forms (`+32 ...`, `0032 ...`) are found for every country by one rule.

| Country | Alone | Announced by a word about phones or a place of the country |
| --- | --- | --- |
| Belgium, Switzerland, Morocco, Algeria, United Kingdom, Ireland, Australia, New Zealand, South Africa | usual groups with the leading 0 | digits without separators |
| Ivory Coast | five pairs of digits | |
| Senegal (`77 123 45 67`), Cameroon (`6 71 23 45 67`), India (`98765 43210`) | these groups | other groups, no separators |
| Canada, United States | `514-555-0199`, `(514) 555-0199` | no separators |
| Luxembourg, Monaco, Tunisia, Singapore | | all national forms, which look like amounts |
| Japan, South Korea, United Arab Emirates, Germany, Netherlands | usual groups with the leading 0 | |
| Portugal, Spain, Italy, Austria, Greece, Poland, Norway, Sweden, Denmark, Turkey, Israel, Saudi Arabia, China, Brazil, Mexico, Argentina, Chile, Colombia | | all national forms |

A number right after "order", "invoice", "version", "serial" or before a unit or a currency is left in clear.

Sources: ITU national numbering plans (<https://www.itu.int/oth/T0202.aspx?parent=T0202>) and <https://en.wikipedia.org/wiki/National_conventions_for_writing_telephone_numbers>.

## Identity, tax, health and company numbers

| Country | Value | Checksum verified | Context needed |
| --- | --- | --- | --- |
| Belgium | register number | modulo 97 | alone with its dots, announced otherwise |
| Belgium | company and VAT number | modulo 97 | alone with `BE` or with dots and a valid key |
| Belgium | identity card | modulo 97 | alone |
| Luxembourg | matricule | date and Luhn | alone when valid, announced otherwise |
| Luxembourg | VAT number | modulo 89 | alone when valid |
| Luxembourg | trade register (RCS) | none | announced |
| Switzerland | AHV/AVS number | EAN-13 | alone when valid, announced otherwise |
| Switzerland | company number `CHE-...` | none | alone |
| Monaco | trade register (RCI) | none | alone with spaces |
| Canada | social insurance number | Luhn | alone with dashes, announced otherwise |
| Canada | business number with `RT`, `RP`, `RC`, Quebec `TQ` | none | alone |
| Canada | Quebec health card | month and day | alone |
| Canada | Ontario health card, NEQ, transit number | none | announced |
| Canada | driving licence, Quebec and Ontario | none | alone |
| Morocco | CIN, CNSS, ICE, IF, RC | none | announced |
| Algeria | NIN, NIF, NIS, RC | none | announced |
| Tunisia | tax number | none | alone |
| Tunisia | CIN, CNSS | none | announced |
| Senegal, Ivory Coast, Cameroon | trade register (OHADA form) | none | alone |
| Senegal, Ivory Coast, Cameroon | identity card, NINEA, CNPS, taxpayer account | none | announced |
| Cameroon | taxpayer number (NIU) | none | alone |
| United Kingdom | national insurance number, driving licence, VAT with `GB` | none | alone |
| United Kingdom | NHS number | modulo 11 | alone in groups when valid, announced otherwise |
| United Kingdom | UTR, company number, sort code | none | announced |
| Ireland | PPS and VAT number | modulo 23 | alone when valid, announced otherwise |
| United States | SSN, Medicare identifier | none | alone with dashes, announced otherwise |
| United States | EIN, ITIN, routing number, driving licence, passport | none | announced |
| Australia | ABN, Medicare card | modulo 89, modulo 10 | alone when valid |
| Australia | TFN, ACN, BSB | none | announced |
| New Zealand | IRD number | modulo 11 | alone with dashes when valid, announced otherwise |
| New Zealand | NHI, NZBN | none | announced |
| South Africa | identity number | date and Luhn | alone when valid, announced otherwise |
| South Africa | company number | none | alone |
| India | Aadhaar | Verhoeff | alone in groups when valid, announced otherwise |
| India | PAN, GSTIN, company number (CIN), driving licence | none | alone |
| India | voter card, UAN, IFSC, passport | none | announced |
| Singapore | NRIC and FIN | modulo 11 | alone when valid, announced otherwise |
| Singapore | UEN | none | alone |

Checksum algorithms: python-stdnum (<https://arthurdejong.org/python-stdnum/>), which cites the notice of each administration. They were written from its published descriptions, no code was copied. The formats without a checksum come from general knowledge of these documents and still need a source each: see "Not covered".

## Addresses

| Country | Form |
| --- | --- |
| Belgium, Luxembourg, Switzerland | number at the end of the street; four-digit code before a main city, after a street, or with `B-`, `L-`, `CH-` |
| Canada | `H2X 3J6` alone, `H2X3J6` after a province or a city |
| United Kingdom | postcode alone with its space, announced without it |
| Ireland | Eircode with letters and digits after its routing key |
| United States | city, state (code or full name) and zip code |
| Australia | suburb, state, code |
| New Zealand, South Africa, Singapore | code after a main city |
| India | flat or plot address; code after a main city or a state |
| West Africa | `BP 1234 Dakar`, `01 BP 4567 Abidjan 01` |

Source: Universal Postal Union addressing sheets (<https://www.upu.int/en/postal-solutions/programmes-services/addressing-solutions>).

## Second circle

Rules in `crates/tv-engine/src/rules/world/tier2.rs`.

| Country | Value | Checksum verified | Context needed |
| --- | --- | --- | --- |
| Brazil | CNPJ, CPF | modulo 11 for a CNPJ without punctuation only | alone with punctuation, announced otherwise |
| Mexico | CURP, RFC | date only | alone |
| Chile | RUT | modulo 11 | alone with dots and a valid key, announced otherwise |
| Argentina | CUIT, CUIL | modulo 11 | alone when valid, announced otherwise |
| Colombia, Portugal, Poland, Czechia, Romania, Bulgaria, Croatia, Slovenia, Greece, Austria, Finland, Iceland, Baltic states, Japan, Russia | personal number | none | announced |
| Norway | fødselsnummer | two keys modulo 11 and date | alone when valid, announced otherwise |
| Turkey | kimlik | none | announced |
| Israel | teudat zehut | Luhn when only the country is near | announced |
| South Korea | resident number | date only | alone with its hyphen |
| China | identity number | modulo 11 and date | alone when valid, announced otherwise |
| Hong Kong | identity card | none | alone with its parenthesis |
| United Arab Emirates | Emirates ID | none | alone |
| United States | driving licence | none | announced: "DL", "driver's license" |
| Czechia, Poland, Denmark, Sweden, Norway, Finland, Netherlands, Italy, Germany, Austria | company number | none | announced |
| All | licence plate, main national shapes | none | announced by "plate", "Kennzeichen", "matrícula", or near a vehicle |
| All | date of birth in German, Spanish, Portuguese, Italian, Dutch, Polish, Nordic, Turkish, Chinese, Japanese, Korean, Russian, Arabic forms | none | announced |

Checksums were tested on published examples or on numbers built for the test. The formats come from general knowledge of the national schemes and were not compared again with an official source.

## Not covered

- Tier 2 countries beyond the tables above. Their addresses and postal codes are found by the models only.
- A postal code of four digits before a small town, without a street before it.
- Licence plates without the word "plate", a vehicle, or the French form `AB-123-CD`.
- Local dates of birth without a word about birth.
- One source per format without a checksum.
