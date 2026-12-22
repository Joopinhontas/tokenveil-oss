//! Artists, as a text about music names them.
//!
//! "Superstar tirée : « Get Lucky » de Daft Punk", "le dernier album de
//! Nekfeu": a singer or a band is public, and the AI needs the name to answer.
//! A player of the same text keeps its mask: only a name told as the author of
//! music, or a name of the list of artists in a text about music, is left in
//! clear, and never where the sentence speaks of business.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::LazyLock;

use crate::generic::{speaks_of_business, words_of};
use crate::lexicon::{is_family, is_given};
use crate::pattern::Regex;

/// Singers, rappers, DJs and bands that several encyclopedias describe, from
/// Wikidata (CC0). See `tools/models/THIRD_PARTY.md`.
static ARTISTS: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| include_str!("artists.txt").lines().collect());

/// Whether the text speaks of music.
pub(crate) fn is_about_music(text: &str) -> bool {
    #[rustfmt::skip]
    const MUSIC: &[&str] = &[
        "album", "albums", "morceau", "morceaux", "chanson", "chansons", "single", "singles", "ep", "remix", "remixes",
        "feat", "ft", "featuring", "playlist", "playlists", "rappeur", "rappeuse", "rappeurs", "chanteur", "chanteuse",
        "chanteurs", "clip", "clips", "concert", "concerts", "tournée", "disque", "disques", "vinyle", "vinyles",
        "discographie", "intégrale", "intégrales", "blind", "song", "songs", "track", "tracks", "lyrics", "paroles",
        "rapper", "singer", "band", "tour", "deezer", "spotify", "soundcloud", "musique", "music", "rap", "titres",
        "légendaire", "légendaires", "superstar", "pressage", "label", "écoute", "écouter", "écouté", "écoutes",
        "listen", "listening", "festival", "showcase", "groupe", "live",
    ];
    words_of(text)
        .iter()
        .any(|word| MUSIC.contains(&word.as_str()))
}

/// Whether `range` is an artist that the text speaks of as such.
pub(crate) fn is_artist(text: &str, range: &Range<usize>, music: bool) -> bool {
    // "de Orelsan": a model may take the preposition with the name.
    let whole = &text[range.clone()];
    let skip = ["de ", "d'", "d’", "by ", "par "]
        .iter()
        .find(|word| whole.starts_with(*word))
        .map_or(0, |word| word.len());
    let range = &(range.start + skip..range.end);
    let value = &text[range.clone()];
    let lower = value.to_lowercase().replace('’', "'");
    // "Hamza", "Angèle": a first name alone may be a player as well.
    let alone = !value.contains(' ') && (is_given(value) || is_family(value));
    // "un concert à Lyon": a place stays one, whatever band shares its name.
    let listed = music
        && !alone
        && !crate::lexicon::is_on_the_map(value)
        && (ARTISTS.contains(lower.as_str())
            || crate::lexicon::is_public_person(value)
            || crate::lexicon::is_public_name(&lower));
    let credited = is_credited(text, range, music);
    if speaks_of_business(text, range) || is_player(text, range, listed || credited) {
        return false;
    }
    listed || credited
}

/// "« Get Lucky » de Daft Punk", "feat. Damso": credits of every text. Then,
/// in a text about music, "l'album de Nekfeu", "Get Lucky · Daft Punk",
/// "Intégrale : Orelsan".
fn is_credited(text: &str, range: &Range<usize>, music: bool) -> bool {
    static CREDIT: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)(?:(?:^|[^\p{L}])(?:feat\.?|ft\.?|featuring|prod\.? by|remixed by|remix de|remix by)",
            r"|[»”\x22] (?:de|d'|d’|by|par))$",
        ))
        .ok()
    });
    static MUSIC: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)(?:(?:^|[^\p{L}])(?:album|albums|morceau|morceaux|chanson|chansons|single|ep|clip|track|tracks|song|songs|tube|tubes|concert|discographie|nouveau projet|dernier projet|rappeur|rappeuse|chanteur|chanteuse|rapper|singer|artiste|artist|dj)(?: \S+){0,2} (?:de|d'|d’|du|des|by|par|of)",
            r"|(?:^|[^\p{L}])(?:le son|les sons|le dernier|le nouveau|légendaire|ultra rare) (?:de|d'|d’)",
            // "en concert avec Justice", "concert à Lyon samedi avec Justice"
            r"|(?:^|[^\p{L}])(?:concert|concerts|live|festival|showcase|tournée|tour)(?: \S+){0,4} (?:avec|with|de|of)",
            r"|(?:^|[^\p{L}])(?:le rappeur|la rappeuse|le chanteur|la chanteuse|the rapper|the singer|artiste ?:|artist ?:|int[ée]grales? ?:)",
            r"|\S ·)$",
        ))
        .ok()
    });
    let before = text[..range.start].trim_end_matches(' ');
    let line = before.rsplit('\n').next().unwrap_or_default();
    let line = &line[line.floor_char_boundary(line.len().saturating_sub(80))..];
    // "Djadja · Aya Nakamura": a title, then who sings it, alone on its line.
    let after = text[range.end..].split('\n').next().unwrap_or_default();
    let listed = line.ends_with(" ·") && (after.trim().is_empty() || after.starts_with(" ·"));
    listed
        || CREDIT.as_ref().is_some_and(|credit| credit.is_match(line))
        || music && MUSIC.as_ref().is_some_and(|credit| credit.is_match(line))
}

/// "Yanis a mis 🔥 à ta Légendaire", "Échange avec Hamza": somebody of the
/// game, told by what they do.
/// "concert avec Justice": with a band of the list or of a concert, in a text
/// about music, "avec" does not make a player.
fn is_player(text: &str, range: &Range<usize>, known: bool) -> bool {
    static DOES: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^ (?:et (?:1 autre|\d+ autres) |and (?:1 other|\d+ others) )?",
            r"(?:a |ont |te |t'|t’|veut |demande |n'a |vient |accepted|declined|gave|challenges|invited|joined|wants|offers|sent|played|drew|beat|liked|follows|followed|replied|requested)",
        ))
        .ok()
    });
    static WITH: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:vendu à|acheté à|sold to|bought from|échange avec|échange de|trade with|trade from|coup de pouce à|message envoyé à|signalement ?:) $").ok()
    });
    static LOOSE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[^\p{L}])(?:avec|with|contre|against|vs\.?) $").ok()
    });
    let after = &text[range.end..];
    let before = &text[..range.start];
    DOES.as_ref().is_some_and(|does| does.is_match(after))
        || WITH.as_ref().is_some_and(|with| with.is_match(before))
        || !known && LOOSE.as_ref().is_some_and(|loose| loose.is_match(before))
}

/// Songs and albums that several encyclopedias describe, from Wikidata (CC0).
static TITLES: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| include_str!("titles.txt").lines().collect());

/// "Djadja · Aya Nakamura", "« Djadja »": a known song is not somebody, in a
/// text about music or where an artist follows it.
pub(crate) fn is_title(text: &str, range: &Range<usize>, music: bool) -> bool {
    let value = &text[range.clone()];
    let lower = value.to_lowercase().replace('’', "'");
    let after = &text[range.end..];
    let quoted = text[..range.start].trim_end().ends_with(['«', '“', '"'])
        && after.trim_start().starts_with(['»', '”', '"']);
    let alone = !value.contains(' ') && (is_given(value) || is_family(value));
    TITLES.contains(lower.as_str())
        && (music || quoted || after.starts_with(" ·"))
        && (!alone || quoted)
        && !speaks_of_business(text, range)
}
