//! Values named by the header of their column: CSV, Markdown tables, SQL
//! `INSERT` and `COPY`.

use std::ops::Range;

use crate::pattern::Regex;

use crate::context::{is_word_and_number, passphrase};
use crate::keys::{accepts, kind_of, Kind};
use crate::scan::{field_score, IDENTIFIER};
use crate::slots::{fits, Slot};

/// Rows read under one header.
const MAX_ROWS: usize = 20_000;

pub(crate) struct Tables {
    sql: Regex,
    gap: Regex,
    cell: Regex,
}

/// What a column holds: a field known by its name, or a place.
#[derive(Clone, Copy)]
enum Column {
    Field(Kind, bool),
    Place(Slot),
    Badge,
    Other,
}

type Found<'f> = &'f mut dyn FnMut(Range<usize>, &'static str, f32);

/// Columns of machines, and of what an organisation names.
#[rustfmt::skip]
const PLACES: &[(Slot, &[&str])] = &[
    (Slot::Host, &["host", "hosts", "hostname", "machine", "machines", "server", "serveur", "servidor", "node", "nœud", "noeud", "instance", "vm", "equipement", "équipement", "device", "computer", "ordinateur", "hôte", "rechner", "docker endpoint", "dns name", "hostnames", "computername", "pc", "asset", "appareil"]),
    (Slot::Space, &["namespace", "namespaces", "tenant", "tenant_id", "tenant_slug", "database", "datname", "bucket", "cluster", "project_id", "workspace", "schema", "schemaname", "context", "base de données", "espace de noms", "client_slug", "customer_slug", "account_slug", "slug", "subdomain", "org_slug", "organization_slug", "shop", "store_code", "site_code", "sharename", "share", "partage"]),
    (Slot::User, &["samaccountname", "utilisateur", "opérateur", "operator", "operateur", "grantee", "rolname", "usename", "user_name", "owner", "auteur", "author", "assignee", "reviewer", "caissier", "login_name", "authinfo", "rep", "sales_rep", "agent", "created_by", "updated_by", "handle", "commercial", "vendeur", "technician", "technicien", "approver", "requester"]),
];

/// Columns that tell that `NAME` is the name of a resource.
#[rustfmt::skip]
const RESOURCES: &[&str] = &[
    "namespace", "ready", "status", "age", "chart", "revision", "docker endpoint", "display name", "data", "type", "cluster-ip", "capacity", "volume", "restarts",
    "engine", "region", "state", "vmid", "driver", "image", "ports",
];

impl Tables {
    pub(crate) fn new() -> Result<Self, crate::pattern::Error> {
        let sql = r"(?i)(?:insert\s+into|replace\s+into|copy)\s+[\w.\x22`\[\]]+\s*\(([^()]{3,2000})\)\s*(values|from\s+stdin)";
        Ok(Self {
            sql: Regex::new(sql)?,
            gap: Regex::new(r"[ \t]{2,}")?,
            cell: Regex::new(r"(?i)<t([hd])(?:\s[^<>]*)?>([^<>]*)</t[hd]>")?,
        })
    }

    pub(crate) fn find(&self, text: &str, mut found: impl FnMut(Range<usize>, &'static str, f32)) {
        let found: Found = &mut found;
        self.statements(text, found);
        records(text, found);
        delimited(text, found);
        self.aligned(text, found);
        self.html(text, found);
    }

    /// Columns aligned with spaces, as printed by command line tools.
    fn aligned(&self, text: &str, found: Found) {
        let mut lines = text.lines().peekable();
        while let Some(header) = lines.next() {
            if header.len() > 400 || !self.gap.is_match(header.trim()) {
                continue;
            }
            let short = |name: &str| name.len() <= 30 && !name.contains([':', '=', '(', '.', '"']);
            let names = || self.gap.split(header.trim());
            let Some(columns) = names().all(short).then(|| kinds(names())).flatten() else {
                continue;
            };
            // Where each column starts, for the rows with an empty cell or with
            // one space only between two cells.
            let starts: Vec<usize> = names()
                .map(|name| name.as_ptr() as usize - header.as_ptr() as usize)
                .collect();
            while let Some(row) = lines.next_if(|row| !row.trim().is_empty()) {
                let size = self.gap.split(row.trim()).count();
                // "3 rows in set (0.01 sec)"
                if size < 2 {
                    continue;
                }
                if size == columns.len() {
                    cells(text, self.gap.split(row.trim()), &columns, found);
                    continue;
                }
                // A wrapped paragraph has letters where the columns start.
                let opens = |start: &usize| {
                    *start == 0 || *start >= row.len() || row.get(start - 1..*start) == Some(" ")
                };
                // "jprudhomme      False   03/02/2025 17:44:50"
                let first = row.find(' ').unwrap_or(row.len());
                let cell = first >= 3
                    && row[first..].starts_with("  ")
                    && header
                        .trim_start()
                        .starts_with(|c: char| c.is_ascii_uppercase())
                    && !names().next().unwrap_or_default().contains(' ');
                if columns.len() < 3 && !cell
                    || starts.iter().filter(|start| !opens(start)).count() > 1
                {
                    continue;
                }
                let cell = |number: usize| {
                    let start = starts[number];
                    if !opens(&start) {
                        return "";
                    }
                    let end = starts.get(number + 1).copied().unwrap_or(row.len());
                    row.get(start..end.min(row.len()))
                        .map_or("", |cell| self.gap.split(cell).next().unwrap_or_default())
                };
                cells(text, (0..starts.len()).map(cell), &columns, found);
            }
        }
    }

    fn html(&self, text: &str, found: Found) {
        let mut names = Vec::new();
        let mut row = Vec::new();
        for cell in self.cell.captures_iter(text) {
            let content = cell.get(2).map_or("", |m| m.as_str());
            if cell[1].eq_ignore_ascii_case("h") {
                if !row.is_empty() {
                    names.clear();
                    row.clear();
                }
                names.push(content);
                continue;
            }
            row.push(content);
            if row.len() % names.len().max(1) == 0 {
                if let Some(columns) = kinds(names.iter().copied()) {
                    let first = row.len() - names.len();
                    cells(text, row[first..].iter().copied(), &columns, found);
                }
            }
        }
    }

    fn statements(&self, text: &str, found: Found) {
        for statement in self.sql.captures_iter(text) {
            let (columns, form) = (&statement[1], &statement[2]);
            let start = form.as_ptr() as usize - text.as_ptr() as usize + form.len();
            let Some(columns) = kinds(columns.split(',')) else {
                continue;
            };
            if form.eq_ignore_ascii_case("values") {
                tuples(text, start, &columns, found);
                continue;
            }
            for row in text[start..].lines().skip(1).take(MAX_ROWS) {
                if row.starts_with("\\.") {
                    break;
                }
                cells(text, row.split('\t'), &columns, found);
            }
        }
    }
}

/// Columns that number the rows: what is numbered depends on the others.
#[rustfmt::skip]
const NUMBERS: &[&str] = &[
    "id", "no", "no.", "n°", "nr", "nr.", "#", "ref", "ref.", "réf", "réf.", "reference", "référence", "referenz", "referencia", "number", "numéro",
    "numero", "nummer", "code",
];

/// Numbers that are always somebody's.
#[rustfmt::skip]
const BADGES: &[&str] = &[
    "badge", "badge_id", "badge_no", "n° badge", "matricule", "locker", "casier", "ext", "ext.", "extension", "poste", "poste tel", "durchwahl", "asset_tag", "asset tag",
    "n° adhérent", "n° client", "no client", "kundennr", "kundennummer", "personalnummer", "personalnr", "member_no", "card_no", "carte",
];

/// Columns of people and companies that only the models read.
#[rustfmt::skip]
const SOMEBODY: &[&str] = &[
    "client", "cliente", "customer", "kunde", "klant", "patient", "tenant", "locataire", "supplier", "fournisseur", "adhérent", "member",
    "assuré", "insured", "demandeur", "caller", "owner",
];

/// Kinds of the columns, when at least one is sensitive.
fn kinds<'t>(names: impl Iterator<Item = &'t str>) -> Option<Vec<Column>> {
    let (mut numbers, mut somebody, mut resources, mut named) = (Vec::new(), false, false, None);
    let mut shown = Vec::new();
    let mut kinds: Vec<Column> = names
        .enumerate()
        .map(|(at, name)| {
            let name = name.trim().trim_matches(['"', '\'', '`', '[', ']', '*']);
            let lower = name.to_lowercase();
            let tail = ["_ext", "last4", "last_4", "last 4", "last four", "_tail"];
            if BADGES.contains(&lower.as_str()) || tail.iter().any(|tail| lower.ends_with(tail)) {
                return Column::Badge;
            }
            if NUMBERS.contains(&lower.as_str()) {
                numbers.push(at);
            }
            somebody |= SOMEBODY.contains(&lower.as_str());
            resources |= RESOURCES.contains(&lower.as_str());
            if lower == "display name" {
                shown.push(at);
            }
            if lower == "name" || lower == "names" {
                named = Some(at);
            }
            let place = PLACES
                .iter()
                .find(|(_, names)| names.contains(&lower.as_str()));
            match (kind_of(name).filter(|_| name.len() <= 48), place) {
                (_, Some((slot, _))) => Column::Place(*slot),
                (Some((kind, certain)), None) => Column::Field(kind, certain),
                (None, None) => Column::Other,
            }
        })
        .collect();
    // `date,client,amount,ref`: the number of a row about somebody is theirs.
    let is_about_somebody = |column: &Column| {
        matches!(
            column,
            Column::Field(Kind::Person | Kind::Organization | Kind::Address, _)
        )
    };
    if somebody || kinds.iter().any(is_about_somebody) {
        for at in numbers {
            kinds[at] = Column::Field(Kind::RowNumber, true);
        }
    }
    // "DISPLAY NAME" of a namespace is the name of a project.
    for at in shown.into_iter().filter(|_| resources && named.is_some()) {
        kinds[at] = Column::Other;
    }
    if let Some(at) = named.filter(|_| resources) {
        kinds[at] = Column::Place(Slot::Named);
    }
    (!kinds.iter().all(|kind| matches!(kind, Column::Other))).then_some(kinds)
}

fn cells<'t>(text: &str, row: impl Iterator<Item = &'t str>, columns: &[Column], found: Found) {
    for (cell, column) in row.zip(columns) {
        let value = cell.trim().trim_matches(['"', '\'', '`']);
        let start = value.as_ptr() as usize;
        let (kind, certain) = match column {
            Column::Other => continue,
            Column::Badge => {
                let digits = value.chars().filter(char::is_ascii_digit).count();
                if digits >= 2 && value.len() <= 24 && !value.contains([' ', ':']) {
                    let start = start - text.as_ptr() as usize;
                    found(start..start + value.len(), "CUSTOMER_REF", IDENTIFIER);
                }
                continue;
            }
            Column::Place(slot) => {
                if let Some((entity, score)) = fits(*slot, value, true) {
                    let start = start - text.as_ptr() as usize;
                    found(start..start + value.len(), entity, score);
                }
                // The name of a column of accounts says as much as a field.
                match slot {
                    Slot::User => (Kind::User, true),
                    _ => continue,
                }
            }
            Column::Field(kind, certain) => (*kind, *certain),
        };
        // A column called "key" holds names as often as secrets.
        if kind == Kind::Person
            && value
                .split(' ')
                .any(|word| matches!(word, "GNU" | "UNIX" | "POSIX" | "BSD"))
        {
            continue;
        }
        let key = kind == Kind::MaybeSecret
            && (is_word_and_number(value) || passphrase(value, 0) == Some(0..value.len()));
        if !value.is_empty() && (key || accepts(kind, certain, value, true)) {
            let start = start - text.as_ptr() as usize;
            found(
                start..start + value.len(),
                kind.entity(),
                field_score(kind.entity()),
            );
        }
    }
}

/// `(1, 'a'), (2, 'b, c')`
fn tuples(text: &str, start: usize, columns: &[Column], found: Found) {
    let mut cell = None;
    let mut row = Vec::new();
    let mut quote = None;
    for (at, byte) in text.bytes().enumerate().skip(start) {
        match (quote, byte) {
            (Some(q), b) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'\'' | b'"') => quote = Some(byte),
            (None, b'(') if cell.is_none() => cell = Some(at + 1),
            (None, b',' | b')') => {
                if let Some(from) = cell {
                    row.push(&text[from..at]);
                    cell = (byte == b',').then_some(at + 1);
                }
                if byte == b')' {
                    cells(text, row.drain(..), columns, found);
                }
            }
            (None, b';') if cell.is_none() => return,
            _ => {}
        }
    }
}

/// `-[ RECORD 1 ]---`, then `full_name | Ada Morvan`: the rows of `psql -x`.
fn records(text: &str, found: Found) {
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if !line.starts_with("-[ RECORD ") && !line.starts_with("*************************** ") {
            continue;
        }
        let mut row = Vec::new();
        let field = |line: &&str| {
            !line.starts_with("-[ ") && !line.starts_with("***") && line.contains(['|', ':'])
        };
        while let Some(line) = lines.next_if(field) {
            row.extend(line.split_once('|').or_else(|| line.split_once(':')));
        }
        if let Some(columns) = kinds(row.iter().map(|(name, _)| *name)) {
            cells(text, row.iter().map(|(_, value)| *value), &columns, found);
        }
    }
}

/// A header line followed by rows with the same number of cells.
fn delimited(text: &str, found: Found) {
    let mut lines = text.lines().peekable();
    let mut above = "";
    while let Some(header) = lines.next() {
        // A row of a Markdown table is no header, whatever its first words.
        let middle = above.starts_with('|') && header.starts_with('|');
        above = header;
        if middle && lines.peek().is_none_or(|row| !row.starts_with("|-")) {
            continue;
        }
        let Some(row) = lines.peek() else {
            return;
        };
        let separator = b";,|\t"
            .iter()
            .map(|s| (count(header, *s), *s))
            .filter(|(n, s)| *n > 0 && (count(row, *s) == *n || *s == b'|'))
            .max();
        let Some((size, separator)) = separator else {
            continue;
        };
        // "    user," is a line of a query.
        let names = header
            .split(separator as char)
            .filter(|name| !name.trim().is_empty());
        let is_header = header.len() <= 4000
            && (separator == b'|' || names.count() > 1)
            && header.split(separator as char).all(|name| {
                let name = name.trim().trim_matches(['"', '\'']);
                name.len() <= 48 && !name.contains(['=', ':', '(', '{', '<', '@'])
            });
        let Some(columns) = is_header
            .then(|| kinds(header.split(separator as char)))
            .flatten()
        else {
            continue;
        };
        let belongs = |row: &str| {
            count(row, separator) == size || separator == b'|' && row.starts_with(['|', '+', '-'])
        };
        for _ in 0..MAX_ROWS {
            let Some(row) = lines.next_if(|row| belongs(row)) else {
                break;
            };
            above = row;
            cells(text, split(row, separator), &columns, found);
        }
    }
}

/// Separators outside double quotes.
fn count(line: &str, separator: u8) -> usize {
    let mut quoted = false;
    line.bytes()
        .filter(|b| {
            quoted ^= *b == b'"';
            *b == separator && !quoted
        })
        .count()
}

fn split(row: &str, separator: u8) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    row.split(move |c: char| {
        quoted ^= c == '"';
        c == separator as char && !quoted
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::expand;

    #[track_caller]
    fn finds(text: &str, expected: &[&str]) {
        let text = expand(text);
        let expected: Vec<String> = expected.iter().map(|v| expand(v)).collect();
        let mut values = Vec::new();
        Tables::new()
            .unwrap()
            .find(&text, |range, _, _| values.push(text[range].to_owned()));
        assert_eq!(values, expected);
    }

    #[test]
    fn delimited_files() {
        finds(
            "id;nom;mot_de_passe;statut\n1;Deschamps;{p14};actif\n2;Ortega;\"a;b{p6}\";actif\n\nx",
            &["Deschamps", "{p14}", "Ortega", "a;b{p6}"],
        );
        finds(
            "id,full_name,plan\n1,Nadège Haddad,free",
            &["Nadège Haddad"],
        );
        finds(
            "| user | password |\n|---|---|\n| jdupont | {p14} |",
            &["jdupont", "{p14}"],
        );
    }

    #[test]
    fn the_number_of_a_row_about_somebody() {
        finds(
            "date,client,amount,ref\n2026-11-02,Tarnbrook,418.20,TD-00917",
            &["Tarnbrook", "TD-00917"],
        );
        finds(
            "| Réf | Locataire |\n|---|---|\n| L-0031 | Kerbrat |",
            &["L-0031", "Kerbrat"],
        );
        finds("id,client\n12,Tarnbrook", &["Tarnbrook"]);
        finds("ref,part,stock\nTD-00917,screws,400", &[]);
    }

    #[test]
    fn sql_rows() {
        finds(
            "INSERT INTO users (id, last_name, password) VALUES (1, 'Roe', '{p14}'), (2, 'Doe', 'x,{p6}');",
            &["Roe", "{p14}", "Doe", "x,{p6}"],
        );
        finds(
            "COPY public.users (id, login, passwd) FROM stdin;\n7\tjdupont\t{p14}\n\\.\nx\ty\tz",
            &["jdupont", "{p14}"],
        );
    }

    #[test]
    fn tables_without_sensitive_columns() {
        finds("id;label;quantity\n12;screws;400", &[]);
        finds("let a, b;\nlet c, d;", &[]);
    }
}
