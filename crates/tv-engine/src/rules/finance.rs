//! Bank accounts, cards and amounts.

use crate::checksum::{self, digits};
use crate::rule::{any, Rule};

/// Numbers whose check digits prove them, even across a line break.
pub(crate) const CHECKED: &[Rule] = &[
    Rule {
        name: "IBAN with a valid key",
        entity: "IBAN_CODE",
        pattern: r"(?-u:\b)[A-Za-z]{2}\d{2}(?:[ \-]?[A-Za-z0-9]{4}){2,7}(?:[ \-]?[A-Za-z0-9]{1,4})?",
        check: |m| m.is_whole() && checksum::iban(m.value()),
        finds: &[
            (
                "virement FR14 2004 1010 0505 0001 3M02 606.",
                "FR14 2004 1010 0505 0001 3M02 606",
            ),
            ("iban=GB82WEST12345698765432;", "GB82WEST12345698765432"),
            ("de89370400440532013000", "de89370400440532013000"),
        ],
        ignores: &[
            "FR14 2004 1010 0505 0001 3M02 607 x",
            "ab12cdef3456ab12cdef3456",
        ],
    },
    Rule {
        name: "card number with a valid key",
        entity: "CREDIT_CARD",
        pattern: r"(?-u:\b)(?:[2-6]\d{3}[ .-]?\d{4}[ .-]?\d{4}[ .-]?\d{4}(?:[ .-]?\d{3})?|3[47]\d{2}[ -]?\d{6}[ -]?\d{5}|3(?:0[0-5]|[68]\d)\d[ -]?\d{6}[ -]?\d{4})(?-u:\b)",
        check: |m| m.is_whole_number() && checksum::luhn(&digits(m.value())),
        finds: &[
            ("card 4242 4242 4242 4242 declined", "4242 4242 4242 4242"),
            ("amex 3782-822463-10005", "3782-822463-10005"),
            ("5555555555554444,ok", "5555555555554444"),
            ("id,card\n7,5555555555554444,12", "5555555555554444"),
        ],
        ignores: &[
            "id 4242424242424241",
            "4242.4242424242424242",
            "trace 1718812345678123",
        ],
    },
];

pub(crate) const RULES: &[Rule] = &[
    Rule {
        name: "IBAN followed by words",
        entity: "IBAN_CODE",
        // Grouped by four like the rule above, but stops where capitals and
        // digits do. A mistyped key is still an account number.
        pattern: r"(?-u:\b)(?:FR|DE|ES|IT|BE|NL|LU|CH|GB|IE|PT|AT|PL|SE|NO|DK|FI|MC|GR|CZ|RO|HU|MA|TN)\d{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3}(?-u:\b))?",
        check: |m| m.is_whole() && digits(m.value()).len() * 2 >= m.value().replace(' ', "").len(),
        finds: &[
            (
                "IBAN FR14 2004 1010 0505 0001 3M02 607 ok",
                "FR14 2004 1010 0505 0001 3M02 607",
            ),
            ("DE64 2225 3631 0018 4137 88", "DE64 2225 3631 0018 4137 88"),
        ],
        ignores: &["FR12 is a road", "GB20 2024 report"],
    },
    Rule {
        name: "card number in groups, whatever its key",
        entity: "CREDIT_CARD",
        pattern: r"(?-u:\b)[3-6]\d{3}(?: \d{4}){3}(?-u:\b)|(?-u:\b)[3-6]\d{3}(?:-\d{4}){3}(?-u:\b)|(?-u:\b)[3-6]\d{3}(?:\.\d{4}){3}(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[
            ("card 4188 4012 8615 3834", "4188 4012 8615 3834"),
            ("carte 4188.4012.8615.3834", "4188.4012.8615.3834"),
        ],
        ignores: &["0000 0000 0000 0000", "4188 4012 8615"],
    },
    Rule {
        name: "masked card number",
        entity: "CREDIT_CARD",
        pattern: r"(?-u:\b)[3-6]\d{3}[ -]?(?:\d{2})?[*xX•.]{2,4}[ -]?[*xX•.]{4}[ -]?\d{4}(?-u:\b)",
        check: any,
        finds: &[("card 4242 42** **** 4242", "4242 42** **** 4242")],
        ignores: &["4242 xx 4242"],
    },
    Rule {
        name: "card security code",
        entity: "CREDIT_CARD",
        pattern: r"(?i)(?-u:\b)(?:cvv2?|cvc2?|cryptogramme|security code)(?:\s+(?:is|est|code|visuel))*\s*[:=#]?\s*(?P<v>\d{3,4})(?-u:\b)",
        check: |m| m.is_whole_number(),
        finds: &[("exp 04/27 cvv 913", "913")],
        ignores: &["cvv 12"],
    },
    Rule {
        name: "bank code",
        entity: "BANK_ACCOUNT",
        pattern: r"(?-u:\b)(?i:bic|swift)(?:\s*/\s*(?i:bic|swift))?(?:\s+(?i:code|est|is))*\s*[:=]?\s*(?P<v>[A-Z]{4}[A-Z]{2}[A-Z0-9]{2}(?:[A-Z0-9]{3})?)(?-u:\b)",
        check: any,
        finds: &[("BIC : BNPAFRPPXXX", "BNPAFRPPXXX")],
        ignores: &["swift compiler", "BIC required"],
    },
    Rule {
        name: "account number in context",
        entity: "BANK_ACCOUNT",
        pattern: r"(?i)(?-u:\b)(?:account|acct|a/c|compte|rib|routing|sort code|konto)(?:\s+(?:number|no\.?|n°|num[eé]ro|bancaire|ending in|is|est))*\s*[:#]?\s*(?P<v>\d{2}[-\d ]{4,28}\d)(?-u:\b)",
        check: |m| m.is_whole_number() && digits(m.value()).len() >= 6,
        finds: &[
            (
                "wire to account 00123 456789, routing 021000021",
                "00123 456789",
            ),
            ("sort code 20-00-00", "20-00-00"),
        ],
        ignores: &["account 12", "accounting 123456789"],
    },
    Rule {
        name: "amounts of money",
        entity: "TRANSACTION_AMOUNT",
        pattern: concat!(
            r"(?:(?-u:\b)\d{1,3}(?:[ .,']\d{3})+(?:[.,]\d{1,2})?|(?-u:\b)\d+(?:[.,]\d{1,2})?)\s?(?:€|EUR(?-u:\b)|USD(?-u:\b)|GBP(?-u:\b)|CHF(?-u:\b)|\$|£|euros?(?-u:\b)|dollars?(?-u:\b)|k€|K€|M€)",
            r"|(?:€|\$|£|(?-u:\b)(?:EUR|USD|GBP|CHF)\s)\s?\d{1,3}(?:[,.' ]\d{3})+(?:[.,]\d{1,2})?(?-u:\b)",
            r"|(?:€|£|(?-u:\b)(?:EUR|USD|GBP|CHF)\s)\s?\d+(?:[.,]\d{1,2})?(?-u:\b)|\$\d+[.,]\d{2}(?-u:\b)|\$\d{3,}(?-u:\b)",
        ),
        check: |m| {
            !m.before(1).ends_with(['.', ',', '-', '$'])
                && !m
                    .after(1)
                    .starts_with(|c: char| c == '{' || c.is_alphanumeric())
        },
        finds: &[
            ("montant=583.85EUR", "583.85EUR"),
            ("facture de 12 500,00 € payée", "12 500,00 €"),
            ("paid $1,250.00 today", "$1,250.00"),
        ],
        ignores: &["echo $1 $2", "price $x", "costs a lot"],
    },
];
