//! Identity numbers, licences, plates and dates of countries outside the
//! first circle of `identity.rs`.
//!
//! Keys: modulus 11 schemes of the Receita Federal (CPF, CNPJ), the Chilean
//! SII (RUT), the Argentine AFIP (CUIT), the Norwegian Skatteetaten, the
//! Turkish NVI, and GB 11643 for China.

use super::identity::is_date;
use crate::checksum::{digits, luhn};
use crate::rule::{any, whole, Match, Rule};

const ID: &str = "NATIONAL_ID";
const COMPANY: &str = "COMPANY_ID";
const PLATE: &str = "LICENSE_PLATE";

fn weighted(digits: &[u32], weights: &[u32]) -> u32 {
    digits.iter().zip(weights).map(|(d, w)| d * w).sum()
}

/// Year without its century, month and day.
fn is_day(month: u32, day: u32) -> bool {
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

fn cnpj(text: &str) -> bool {
    let d = digits(text);
    let key = |sum: u32| if sum % 11 < 2 { 0 } else { 11 - sum % 11 };
    d.len() == 14
        && key(weighted(&d[..12], &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2])) == d[12]
        && key(weighted(&d[..13], &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2])) == d[13]
}

fn chilean_rut(text: &str) -> bool {
    let Some((body, key)) = text.rsplit_once('-') else {
        return false;
    };
    let mut body = digits(body);
    body.reverse();
    let expected = 11 - weighted(&body, &[2, 3, 4, 5, 6, 7, 2, 3]) % 11;
    match expected {
        11 => key == "0",
        10 => key.eq_ignore_ascii_case("k"),
        n => key.parse() == Ok(n),
    }
}

fn argentine_cuit(text: &str) -> bool {
    let d = digits(text);
    d.len() == 11 && weighted(&d, &[5, 4, 3, 2, 7, 6, 5, 4, 3, 2, 1]).is_multiple_of(11)
}

fn norwegian(text: &str) -> bool {
    let d = digits(text);
    d.len() == 11
        // Numbers of temporary residents add 40 to the day.
        && is_day(d[2] * 10 + d[3], (d[0] * 10 + d[1]) % 40)
        && weighted(&d, &[3, 7, 6, 1, 8, 9, 4, 5, 2, 1]).is_multiple_of(11)
        && weighted(&d, &[5, 4, 3, 2, 7, 6, 5, 4, 3, 2, 1]).is_multiple_of(11)
}

fn chinese(text: &str) -> bool {
    const WEIGHTS: [u32; 17] = [7, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];
    const KEYS: &[u8; 11] = b"10X98765432";
    let d = digits(text);
    d.len() >= 17
        && is_day(d[10] * 10 + d[11], d[12] * 10 + d[13])
        && text.bytes().last().is_some_and(|b| {
            b.to_ascii_uppercase() == KEYS[(weighted(&d[..17], &WEIGHTS) % 11) as usize]
        })
}

fn korean(text: &str) -> bool {
    let d = digits(text);
    d.len() == 13 && is_day(d[2] * 10 + d[3], d[4] * 10 + d[5])
}

/// Four letters, a date, then what the administration adds.
fn mexican(text: &str) -> bool {
    let d = digits(text);
    d.len() >= 6 && is_day(d[2] * 10 + d[3], d[4] * 10 + d[5])
}

fn enough_digits(m: &Match) -> bool {
    m.is_whole() && digits(m.value()).len() >= 5 && !is_date(m.value())
}

/// A plate has capitals and digits, or an announced shape of its own.
fn is_plate(m: &Match) -> bool {
    let count = digits(m.value()).len();
    m.is_whole() && (2..=7).contains(&count) && !m.after(8).trim_start().starts_with(['%', '€'])
}

pub(crate) const RULES: &[Rule] = &[
    // Numbers that stand alone
    Rule {
        name: "Brazilian company number",
        entity: COMPANY,
        pattern: r"(?-u:\b)\d{2}\.\d{3}\.\d{3}/\d{4}-\d{2}(?-u:\b)|(?-u:\b)\d{14}(?-u:\b)",
        check: |m| {
            m.is_whole_number()
                && (m.value().contains('/')
                    || cnpj(m.value()) && m.preceded_by(30, &["cnpj", "empresa"]))
        },
        finds: &[
            ("A empresa 11.222.333/0001-81 pagou", "11.222.333/0001-81"),
            ("CNPJ 11222333000181", "11222333000181"),
        ],
        ignores: &["trace 11222333000181", "11.222.333 visitors"],
    },
    Rule {
        name: "Brazilian CPF with its dots",
        entity: ID,
        pattern: r"(?-u:\b)\d{3}\.\d{3}\.\d{3}-\d{2}(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[("CPF do cliente: 529.982.247-25", "529.982.247-25")],
        ignores: &["529.982.247", "1.529.982.247-25"],
    },
    Rule {
        name: "Mexican CURP and RFC",
        entity: ID,
        pattern: r"(?-u:\b)(?:[A-Z]{4}\d{6}[HMX][A-Z]{5}[A-Z0-9]\d|[A-ZÑ&]{4}\d{6}[A-Z0-9]{2}[A0-9])(?-u:\b)",
        check: |m| m.is_whole() && mexican(m.value()),
        finds: &[
            ("CURP HEGG560427MVZRRL04", "HEGG560427MVZRRL04"),
            ("RFC GODE561231GR8", "GODE561231GR8"),
        ],
        ignores: &["HEGG569927MVZRRL04", "ABCD991399GR8"],
    },
    Rule {
        name: "Norwegian identity number",
        entity: ID,
        pattern: r"(?-u:\b)\d{6} ?\d{5}(?-u:\b)",
        check: |m| m.is_whole_number() && norwegian(m.value()),
        finds: &[("hun har 01010750160 som", "01010750160")],
        ignores: &["id 01010750161", "010107501600"],
    },
    Rule {
        name: "South Korean resident number",
        entity: ID,
        pattern: r"(?-u:\b)\d{6}-[1-8]\d{6}(?-u:\b)",
        check: |m| m.is_whole_number() && korean(m.value()),
        finds: &[("주민등록번호 900101-1234568", "900101-1234568")],
        ignores: &["serial 901301-1234568", "900101-12345"],
    },
    Rule {
        name: "Chinese identity number",
        entity: ID,
        pattern: r"(?-u:\b)[1-9]\d{16}[\dXx](?-u:\b)",
        check: |m| m.is_whole_number() && chinese(m.value()),
        finds: &[("身份证 11010519491231002X", "11010519491231002X")],
        ignores: &["id 110105194912310021"],
    },
    Rule {
        name: "Hong Kong identity card",
        entity: ID,
        pattern: r"(?-u:\b)[A-Z]{1,2}\d{6}\([0-9A]\)",
        check: |m| !m.before(1).ends_with(['_', '.', '-']),
        finds: &[("HKID A123456(3)", "A123456(3)")],
        ignores: &["A12345(3)", "fn_A123456(3)"],
    },
    Rule {
        name: "Emirates ID",
        entity: ID,
        pattern: r"(?-u:\b)784[- ]?(?:19|20)\d{2}[- ]?\d{7}[- ]?\d(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[("carte 784-1980-1234567-8", "784-1980-1234567-8")],
        ignores: &["file 784-1980 archived"],
    },
    Rule {
        name: "Chilean RUT",
        entity: ID,
        pattern: r"(?-u:\b)\d{1,2}\.\d{3}\.\d{3}-[\dkK](?-u:\b)|(?-u:\b)\d{7,8}-[\dkK](?-u:\b)",
        check: |m| {
            let named = m.preceded_by(16, &["rut", "run", "r.u.t"]);
            m.is_whole_number() && (named || m.value().contains('.') && chilean_rut(m.value()))
        },
        finds: &[
            ("el señor 12.345.678-5 firmó", "12.345.678-5"),
            ("RUT 12345678-5", "12345678-5"),
        ],
        ignores: &["12.345.678-4 units", "build 12345678-5"],
    },
    Rule {
        name: "Argentine CUIT",
        entity: ID,
        pattern: r"(?-u:\b)(?:20|23|24|27|30|33|34)-\d{8}-\d(?-u:\b)",
        check: |m| {
            m.is_whole_number()
                && (argentine_cuit(m.value()) || m.preceded_by(16, &["cuit", "cuil"]))
        },
        finds: &[
            ("factura a 20-12345678-6", "20-12345678-6"),
            ("CUIL 27-12345678-9", "27-12345678-9"),
        ],
        ignores: &["lot 20-12345678-5"],
    },
    // Announced by their name
    Rule {
        name: "identity number after its name, second circle",
        entity: ID,
        pattern: concat!(
            r"(?i)(?:(?-u:\b)(?:t\.c\.(?: kimlik)?(?: no)?|tc kimlik(?: no)?|kimlik(?: no)?|f[øo]dselsnummer|f[øo]dselsnr|personnr|curp|rfc|cpf|cnpj|cuit|cuil|rut|(?-i:RG)|c[ée]dula(?: de ciudadan[íi]a)?|teudat zehut|israeli id|my ?number|hkid|emirates id|iqama",
            r"|resident registration(?: number)?|nip|rodn[ée] [čc][íi]slo|cnp|cod numeric personal|egn|oib|jmbg|emšo|emso|afm|amka|nif|nuip|cart[ãa]o de cidad[ãa]o|bilhete de identidade|henkil[öo]tunnus|kennitala|asmens kodas|isikukood|personas kods",
            r"|personalausweis(?:nummer)?|ausweisnummer|steuernummer|steuer-?nr|sozialversicherungsnummer|svnr|rentenversicherungsnummer|krankenversicherungsnummer|tessera sanitaria|tarjeta sanitaria|seguridad social|n[úu]mero de identificaci[óo]n)",
            r"|주민등록번호|外国人登録|マイナンバー|個人番号|身份证(?:号码?)?|身分證|תעודת זהות|ת\.ז\.?|ΑΦΜ|ΑΜΚΑ|ИНН|СНИЛС|паспорт|رقم الهوية|الهوية)",
            r"(?:\s*(?:number|n[úu]mero|nummer|numarası|no|n[°ºr]|is|est|es|ist|é|è|er)(?-u:\b)\.?|(?: \p{Ll}{1,12}){1,3} ?:)?[\s:：=#.(]{0,3}(?P<v>(?-i:[A-Z]{0,2})\d[\d]*(?:[ ./-]?(?-i:[A-Z0-9]{0,6}\d[A-Z0-9]{0,6})){0,6}(?:-[\dkK])?)(?-u:\b)",
        ),
        check: enough_digits,
        finds: &[
            ("T.C. Kimlik No: 10000000146", "10000000146"),
            ("fødselsnummer 010107 50160", "010107 50160"),
            ("マイナンバー 1234 5678 9018", "1234 5678 9018"),
            ("Teudat zehut 123456782", "123456782"),
            ("cédula 1.020.345.678", "1.020.345.678"),
            ("rodné číslo 736028/5163", "736028/5163"),
            ("ΑΦΜ 094014201", "094014201"),
        ],
        ignores: &[
            "RFC 7519",
            "RUN 12345",
            "TC 100000 tokens",
            "RG 12",
            "run 2024-12-18",
            "rut 5",
        ],
    },
    Rule {
        name: "company number after its name, second circle",
        entity: COMPANY,
        pattern: r"(?i)(?-u:\b)(?:i[čc]o|di[čc]|krs|regon|cif|nipc|cvr(?:-nr)?|org\.? ?nr|organisasjonsnummer|organisationsnummer|handelsregister(?:nummer)?|hr[ab]|kvk(?:-nummer)?|partita iva|p\. ?iva|y-tunnus|firmenbuchnummer|fn)(?-u:\b)(?:\s*(?:nr|no|number|nummer|n[°º])\.?)?[ \t:=#.]{0,3}(?P<v>(?-i:[A-Z]{0,3})\d(?:[ .-]?\d){5,13}(?-i:[a-zA-Z]?))(?-u:\b)",
        check: enough_digits,
        finds: &[
            ("IČO 27074358", "27074358"),
            ("P. IVA 01234567890", "01234567890"),
            ("KvK-nummer 12345678", "12345678"),
        ],
        ignores: &["HRB 12", "fn main() 2024", "cif 2024-12-18"],
    },
    Rule {
        name: "driving licence that starts with letters",
        entity: ID,
        pattern: r"(?i)(?-u:\b)(?:driver'?s?'?|driving) (?:licen[cs]e|lic\.?)(?: ?(?:number|no\.?|n°|#|is|:))*[ \t]+(?P<v>(?-i:[A-Z][A-Z0-9*]{7,17}))(?-u:\b)",
        check: |m| digits(m.value()).len() >= 2,
        finds: &[("driver's licence WDLABCD456DG", "WDLABCD456DG")],
        ignores: &["driver license REQUIREMENTS"],
    },
    Rule {
        name: "American driving licence",
        entity: ID,
        // Between one letter and nothing, then 6 to 14 digits: the shape
        // changes with the state, so that the name has to be there.
        pattern: concat!(
            r"(?-u:\b)(?:(?-i:DL|D\.L\.|OLN|CDL)|(?i:(?:her|his|my|your|their|our) licen[cs]e|driver'?s?'? licen[cs]e|driver'?s?'? lic\.?|driving licen[cs]e|licen[cs]e d[el] conducir|f[üu]hrerschein(?:nummer)?|rijbewijs|patente di guida|carta de condu[çc][ãa]o|permiso de conducir))",
            r"(?i:[\s-]*(?:number|no|num|nr|n°|is|\([A-Z]{2}\)|[A-Z]{2}(?-u:\b))\.?){0,3}[ \t:=#(]{0,4}(?P<v>(?-i:[A-Z]{0,3})[ -]?\d(?:[ -]?[\dA-Z]){5,15})(?-u:\b)",
        ),
        check: enough_digits,
        finds: &[
            ("DL# D1234562 issued in CA", "D1234562"),
            ("Texas DL 12345678", "12345678"),
            ("NY driver license 912 345 678", "912 345 678"),
            ("driver's license number D4412087", "D4412087"),
        ],
        ignores: &["DL 100 Mbps", "the driver license expired", "DL 2024-12-18"],
    },
    Rule {
        name: "Israeli identity number in an English or French text",
        entity: ID,
        pattern: r"(?i)(?-u:\b)(?:israel\p{L}*|tel[ -]aviv)[^\n\d]{0,30}(?P<v>\d{9})(?-u:\b)",
        check: |m| m.is_whole_number() && luhn(&digits(m.value())),
        finds: &[("israeli citizen, ID 123456782", "123456782")],
        ignores: &["israel 123456783"],
    },
    // Plates
    Rule {
        name: "licence plate after its name, any country",
        entity: PLATE,
        pattern: concat!(
            r"(?i)(?-u:\b)(?:(?:licen[cs]e |number |registration )?plate|licen[cs]e tag|reg(?:istration)?(?: (?:no|number|mark))?|immatricul\p{L}*|plaque(?: d'immatriculation)?|kennzeichen|kenteken|nummernschild|nummerplaat|matr[íi]cula|targa|placa|tablica rejestracyjna|registreringsnummer|rego|kontrollschild)",
            r"(?:\s+(?:is|est|ist|number|no|n°|es|è|é|nr|(?:del?|der|du|de la|des|of the|van de|von) \p{Ll}{3,12}))*\s*[:=#]?\s*[\x22'«]?(?P<v>(?-i:",
            // Switzerland, Germany: letters, then digits.
            r"[A-ZÄÖÜ]{1,3}[ -][A-Z]{1,2}[ -]?\d{1,4}[EH]?|[A-Z]{2}[ -]?\d{3}[ -]?[A-Z]{2}|[A-Z]{2}[ -]?\d{1,6}",
            // Spain, Netherlands, Belgium, California, Italy, United Kingdom, Poland, Brazil.
            r"|\d{4}[ -]?[BCDFGHJKLMNPRSTVWXYZ]{3}|[A-Z0-9]{1,3}-[A-Z0-9]{2,4}-[A-Z0-9]{1,3}|\d[A-Z]{3}\d{3}|[A-Z]{2}\d{2} ?[A-Z]{3}|[A-Z]{2,3} ?[A-Z0-9]{4,5}|[A-Z]{3}[ -]?\d[A-Z0-9]\d{2}|[A-Z]{3}[ -]?\d{3,4}|[A-Z]{3} ?\d{2}[A-Z]|\d{1,3}[ -][A-Z]{1,3}[ -]\d{1,5}|\d{1,5}[ -][A-Z][ -]\d{1,2}",
            r"))(?-u:\b)",
        ),
        check: is_plate,
        finds: &[
            ("Kennzeichen M-AB 1234", "M-AB 1234"),
            ("plaque VD 123456", "VD 123456"),
            ("matrícula 1234 BCD", "1234 BCD"),
            ("plate 7ABC123 spotted", "7ABC123"),
            ("targa AB 123 CD", "AB 123 CD"),
            ("immatriculée 12345-A-6", "12345-A-6"),
            ("Kenteken 12-ABC-3", "12-ABC-3"),
        ],
        ignores: &[
            "plate 5",
            "registration form",
            "plaque de 12",
            "reg 2024-12-18",
        ],
    },
    Rule {
        name: "licence plate near a vehicle",
        entity: PLATE,
        pattern: r"(?i)(?-u:\b)(?:car|van|truck|vehicle|taxi|scooter|motorbike|voiture|v[ée]hicule|camion(?:nette)?|fourgon|furgoneta|camioneta|furgone|moto|auto|wagen|coche|macchina|clio|golf|tesla|peugeot|renault|toyota|bmw|audi|ford)[^\n\d]{0,30}?(?P<v>(?-i:[A-Z]{2}\d{2} ?[A-Z]{3}|\d[A-Z]{3}\d{3}|[A-Z]{2}[ -]\d{3}[ -][A-Z]{2}|\d-[A-Z]{3}-\d{3}|\d{4} [BCDFGHJKLMNPRSTVWXYZ]{3}|[A-ZÄÖÜ]{1,3}-[A-Z]{1,2} \d{1,4}))(?-u:\b)",
        check: whole,
        finds: &[
            ("the blue van AB12 CDE is", "AB12 CDE"),
            ("voiture garée, 1-ABC-234", "1-ABC-234"),
        ],
        ignores: &["car 1234 USD", "the truck carried 12 boxes"],
    },
    // Dates of birth as each language writes them
    Rule {
        name: "date of birth in other languages",
        entity: "DATE_OF_BIRTH",
        pattern: concat!(
            r"(?i)(?:(?-u:\b)(?:geboren(?: am| op)?|geb\.?|geburtsdatum|geboortedatum|geboren te \p{L}+ op|nacid[oa](?: el)?|nascid[oa](?: em)?|nascimento|fecha de nacimiento|f\. ?nac\.?|data di nascita|nat[oa](?: il)?|urodzon[ya]|data urodzenia|f[øöo]dt|f[öø]dd|f[øöo]dselsdato|syntynyt|do[ğg]um tarihi|n[ée]e? le|born(?: on)?|dob|d\.o\.b\.?|date of birth|birth ?date)|生年月日|出生日期|생년월일|дата рождения|تاريخ الميلاد)",
            r"(?:[ \t]*\([^)\n]{2,14}\))?[\s:：=]{0,3}(?:the )?(?P<v>\d{1,2}\.? ?(?:de |di )?\p{L}{3,10}\.? ?(?:de |del |di )?\d{4}|\d{1,2}[ ./-]{1,2}\d{1,2}[ ./-]{1,2}(?:\d{4}|\d{2})|\d{1,2}[ -]\p{L}{3,9}[ -]\d{2,4}|\d{4} ?[年./-] ?\d{1,2} ?[月./-] ?\d{1,2}日?|\d{4}년 ?\d{1,2}월 ?\d{1,2}일)",
        ),
        check: any,
        finds: &[
            ("geboren am 3. März 1971", "3. März 1971"),
            ("nacido el 4 de mayo de 1969", "4 de mayo de 1969"),
            ("生年月日：1985年4月12日", "1985年4月12日"),
            ("DOB: 04-Jul-1976", "04-Jul-1976"),
            ("data urodzenia 12.03.1975", "12.03.1975"),
        ],
        ignores: &["born in 2024", "nato summit 2024"],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altered_numbers_fail() {
        assert!(cnpj("11.222.333/0001-81") && !cnpj("11.222.333/0001-82"));
        assert!(chilean_rut("12.345.678-5") && !chilean_rut("12.345.678-6"));
        assert!(argentine_cuit("20-12345678-6") && !argentine_cuit("20-12345678-7"));
        assert!(norwegian("01010750160") && !norwegian("01010750170"));
        assert!(chinese("11010519491231002X") && !chinese("110105194912310021"));
    }
}
