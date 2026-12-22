"""Seeded factories for fictitious values. Nothing here comes from real data.

Identifiers carry valid checksums where the real format has one, so that an
engine validating them is judged fairly. Secrets are assembled from a public
prefix and random characters at runtime: no secret-looking literal is stored.
"""
import base64
import random
import string

LOWER = string.ascii_lowercase
DIGITS = string.digits
ALNUM = string.ascii_letters + string.digits
HEX = "0123456789abcdef"
B64 = ALNUM + "+/"
URLSAFE = ALNUM + "-_"

# provider -> (prefix, alphabet, length of the random part, suffix)
PROVIDER_SECRETS = {
    "anthropic": ("sk-" + "ant-api03-", URLSAFE, 93, "AA"),
    "openai": ("sk-" + "proj-", URLSAFE, 74, ""),
    "openai_legacy": ("sk" + "-", ALNUM, 48, ""),
    "github_classic": ("gh" + "p_", ALNUM, 36, ""),
    "github_app": ("gh" + "s_", ALNUM, 36, ""),
    "github_fine_grained": ("github" + "_pat_", ALNUM, 22, "_" + "x" * 12),
    "gitlab": ("gl" + "pat-", URLSAFE, 20, ""),
    "slack_bot": ("xo" + "xb-", DIGITS, 12, ""),
    "slack_app": ("xa" + "pp-1-", ALNUM, 40, ""),
    "stripe": ("sk" + "_live_", ALNUM, 24, ""),
    "stripe_webhook": ("wh" + "sec_", ALNUM, 32, ""),
    "google_api": ("AI" + "za", URLSAFE, 35, ""),
    "google_oauth": ("GOC" + "SPX-", URLSAFE, 28, ""),
    "aws_access": ("AK" + "IA", string.ascii_uppercase + "234567", 16, ""),
    "npm": ("np" + "m_", ALNUM, 36, ""),
    "dockerhub": ("dckr" + "_pat_", URLSAFE, 27, ""),
    "huggingface": ("h" + "f_", string.ascii_letters, 34, ""),
    "groq": ("gs" + "k_", ALNUM, 52, ""),
    "xai": ("xa" + "i-", ALNUM, 80, ""),
    "replicate": ("r" + "8_", ALNUM, 37, ""),
    "sendgrid": ("S" + "G.", URLSAFE, 22, "." + "Zq3" * 14 + "a"),
    "digitalocean": ("do" + "p_v1_", HEX, 64, ""),
    "databricks": ("da" + "pi", HEX, 32, ""),
    "grafana": ("gl" + "sa_", ALNUM, 32, "_" + "1a2b3c4d"),
    "vault": ("hv" + "s.", URLSAFE, 90, ""),
    "linear": ("lin" + "_api_", ALNUM, 40, ""),
    "notion": ("nt" + "n_", ALNUM, 46, ""),
    "figma": ("fi" + "gd_", URLSAFE, 40, ""),
    "postman": ("PM" + "AK-", HEX, 24, "-" + "3f" * 17),
    "shopify": ("shp" + "at_", HEX, 32, ""),
    "newrelic": ("NR" + "AK-", string.ascii_uppercase + DIGITS, 27, ""),
    "doppler": ("dp" + ".pt.", ALNUM, 43, ""),
    "tailscale": ("tsk" + "ey-auth-", ALNUM, 12, "-" + "Qw8" * 10),
    "pypi": ("py" + "pi-AgEIcHlwaS5vcmc", URLSAFE, 70, ""),
    "supabase": ("sb" + "p_", HEX, 40, ""),
    "sentry": ("sn" + "tryu_", HEX, 64, ""),
    "perplexity": ("pp" + "lx-", ALNUM, 48, ""),
}

FIRST = [
    "Sophie", "Karim", "Anaïs", "Aminata", "Giulia", "Mehdi", "Oksana", "Yann", "Clémence", "Hervé",
    "Nolwenn", "Ousmane", "Rachida", "Bertille", "Maëlys", "Siobhan", "Declan", "Harriet", "Duncan", "Imogen",
    "Priyanka", "Arjun", "Takumi", "Linh", "Søren", "Agnieszka", "Tomasz", "Ayşe", "Emre", "Thandiwe",
    "Jean-Baptiste", "Marie-Laure", "Benoît", "Fatoumata", "Gwendal", "Rosalind", "Esperanza", "Ludmila", "Nadège", "Corentin",
]
LAST = [
    "Marchand", "Benali", "Lefèvre", "Diallo", "Østergaard", "Rossi", "Haddad", "Kovalenko", "Le Goff", "Nguyen",
    "Boulanger", "Perrin", "O'Connell", "MacLeod", "Fitzgerald", "Van den Berg", "Wiśniewski", "Yıldız", "Iyer", "Yamamoto",
    "Deschamps", "Kermadec", "Traoré", "Guérin", "Petitjean", "Whitfield", "Ashworth", "Castellanos", "Müller", "Zeroual",
    "Montgolfier", "Ndiaye", "Bouchareb", "Delacroix", "Hennebelle", "Papadopoulos", "Lindqvist", "Abernathy", "Ortega", "Vasseur",
]
WORDS = ["acme", "borealis", "cobalt", "delphi", "ember", "fjord", "granite", "helios", "indigo", "juniper"]
FR_STREETS = ["rue des Lilas", "avenue Jean Jaurès", "chemin du Moulin", "impasse Bellevue", "boulevard Voltaire",
              "place de la République", "allée des Tilleuls", "quai de la Tournelle"]
FR_CITIES = [("31400", "Toulouse"), ("69003", "Lyon"), ("44000", "Nantes"), ("13006", "Marseille"), ("35000", "Rennes")]
EN_STREETS = ["Baker Street", "Maple Avenue", "Oak Lane", "Kingsway Road", "Sunset Boulevard", "Park Drive"]
MONTHS_FR = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre",
             "novembre", "décembre"]
MONTHS_EN = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
             "November", "December"]


def luhn_digit(body: str) -> str:
    total = 0
    for index, char in enumerate(reversed(body)):
        digit = int(char) * (2 if index % 2 == 0 else 1)
        total += digit - 9 if digit > 9 else digit
    return str(-total % 10)


class Values:
    """Random value source. `pools` lets a split use its own names and words."""

    def __init__(self, rng: random.Random, first=None, last=None, words=None):
        self.rng = rng
        self._first = first or FIRST
        self._last = last or LAST
        self._words = words or WORDS

    # --- primitives ---------------------------------------------------------
    def pick(self, seq):
        return seq[self.rng.randrange(len(seq))]

    def int(self, low: int, high: int) -> int:
        return self.rng.randrange(low, high + 1)

    def chars(self, length: int, alphabet: str = ALNUM) -> str:
        return "".join(self.pick(alphabet) for _ in range(length))

    def digits(self, length: int) -> str:
        return self.chars(length, DIGITS)

    def hex(self, length: int) -> str:
        return self.chars(length, HEX)

    def word(self) -> str:
        return self.pick(self._words)

    # --- people and contact -------------------------------------------------
    def first(self) -> str:
        return self.pick(self._first)

    def last(self) -> str:
        return self.pick(self._last)

    def name(self) -> str:
        return f"{self.first()} {self.last()}"

    def login(self) -> str:
        return f"{self.chars(1, LOWER)}{self.chars(6, LOWER)}"

    def email(self) -> str:
        return f"{self.chars(6, LOWER)}.{self.chars(7, LOWER)}@{self.word()}{self.chars(3, LOWER)}.com"

    def phone_fr(self, sep: str = " ") -> str:
        return sep.join(["0" + self.pick("67")] + [self.digits(2) for _ in range(4)])

    def phone_fr_intl(self, sep: str = " ") -> str:
        return sep.join(["+33", self.pick("67")] + [self.digits(2) for _ in range(4)])

    def phone_us(self) -> str:
        return f"({self.int(201, 989)}) {self.int(200, 989)}-{self.digits(4)}"

    def phone_uk(self) -> str:
        return f"+44 7{self.digits(3)} {self.digits(6)}"

    def date(self, fmt: str = "{d:02d}/{m:02d}/{y}") -> str:
        month = self.int(1, 12)
        return fmt.format(d=self.int(1, 28), m=month, y=self.int(1945, 2004),
                          fr=MONTHS_FR[month - 1], en=MONTHS_EN[month - 1])

    def address_fr(self) -> str:
        return f"{self.int(2, 180)} {self.pick(FR_STREETS)}"

    def address_en(self) -> str:
        return f"{self.int(2, 980)} {self.pick(EN_STREETS)}"

    # --- network ------------------------------------------------------------
    def ip(self) -> str:
        return f"{self.int(11, 99)}.{self.int(1, 254)}.{self.int(1, 254)}.{self.int(1, 254)}"

    def ip_private(self) -> str:
        return f"10.{self.int(0, 250)}.{self.int(0, 250)}.{self.int(1, 250)}"

    def ipv6(self) -> str:
        return "2001:db8:" + ":".join(self.hex(4) for _ in range(6))

    def mac(self, sep: str = ":") -> str:
        return sep.join(self.hex(2) for _ in range(6))

    def host(self) -> str:
        return f"srv-{self.chars(5, LOWER)}-0{self.int(1, 9)}.corp.local"

    # --- financial and national identifiers ----------------------------------
    def iban_fr(self) -> str:
        bban = "30004" + self.digits(5) + self.digits(11) + self.digits(2)
        return f"FR{98 - int(bban + '152700') % 97:02d}{bban}"

    def iban_de(self) -> str:
        bban = self.digits(18)
        return f"DE{98 - int(bban + '131400') % 97:02d}{bban}"

    def card(self) -> str:
        body = self.pick(["4", "51", "55"])
        body += self.digits(15 - len(body))
        return body + luhn_digit(body)

    def nir(self) -> str:
        body = (f"{self.pick('12')}{self.int(50, 99)}{self.int(1, 12):02d}{self.int(10, 95)}"
                f"{self.int(1, 900):03d}{self.int(1, 900):03d}")
        return f"{body}{97 - int(body) % 97:02d}"

    def ssn_us(self) -> str:
        return f"{self.int(101, 665)}-{self.int(10, 99)}-{self.int(1000, 9999)}"

    def nino_uk(self) -> str:
        return f"{self.pick('ABCEGHJ')}{self.pick('ABCEGHJ')}{self.digits(6)}{self.pick('ABCD')}"

    def cpr_dk(self) -> str:
        return f"{self.int(1, 28):02d}{self.int(1, 12):02d}{self.int(50, 99)}-{self.digits(4)}"

    def dni_es(self) -> str:
        number = self.int(10000000, 99999999)
        return f"{number}{'TRWAGMYFPDXBNJZSQVHLCKE'[number % 23]}"

    def nrn_be(self) -> str:
        yy, mm, dd, seq = self.int(50, 99), self.int(1, 12), self.int(1, 28), self.int(1, 997)
        check = 97 - int(f"{yy}{mm:02d}{dd:02d}{seq:03d}") % 97
        return f"{yy}.{mm:02d}.{dd:02d}-{seq:03d}.{check:02d}"

    def ahv_ch(self) -> str:
        body = "756" + self.digits(9)
        total = sum(int(c) * (3 if i % 2 else 1) for i, c in enumerate(body))
        full = body + str(-total % 10)
        return f"{full[:3]}.{full[3:7]}.{full[7:11]}.{full[11:]}"

    def passport_fr(self) -> str:
        return f"{self.digits(2)}{self.chars(2, string.ascii_uppercase)}{self.digits(5)}"

    # --- secrets --------------------------------------------------------------
    def password(self) -> str:
        """Human-made style: a capitalised word, digits and symbols."""
        return f"{self.chars(1, string.ascii_uppercase)}{self.chars(6, LOWER)}{self.pick('!@#%*?')}{self.digits(3)}{self.pick('!*?_-')}{self.chars(2)}"

    def password_plain(self) -> str:
        return self.chars(8, LOWER) + self.digits(3)

    def token(self, length: int = 40) -> str:
        return self.chars(length)

    def secret(self, provider: str) -> str:
        prefix, alphabet, length, suffix = PROVIDER_SECRETS[provider]
        return prefix + self.chars(length, alphabet) + suffix

    def jwt(self) -> str:
        def part(raw):
            return base64.urlsafe_b64encode(raw.encode()).decode().rstrip("=")
        header = part('{"alg":"HS256","typ":"JWT"}')
        return f"{header}.{part('{\"sub\":\"' + self.digits(10) + '\",\"iat\":1718000000}')}.{self.chars(43, URLSAFE)}"

    def pem(self, kind: str = "RSA PRIVATE") -> str:
        body = "\n".join(self.chars(64, B64) for _ in range(3))
        return f"-----BEGIN {kind} KEY-----\n{body}\n-----END {kind} KEY-----"

    def uuid(self) -> str:
        return f"{self.hex(8)}-{self.hex(4)}-4{self.hex(3)}-{self.pick('89ab')}{self.hex(3)}-{self.hex(12)}"


def grouped(value: str, size: int = 4, sep: str = " ") -> str:
    return sep.join(value[i:i + size] for i in range(0, len(value), size))


def grouped_nir(nir: str) -> str:
    cuts = [0, 1, 3, 5, 7, 10, 13, 15]
    return " ".join(nir[a:b] for a, b in zip(cuts, cuts[1:]))


def b64(value: str) -> str:
    return base64.b64encode(value.encode()).decode()
