//! Names in another script inside a text in Latin letters.
//!
//! A French or English text quotes a few words of Korean, Japanese, Chinese,
//! Arabic or Cyrillic for one reason most of the time: they are a name. The
//! surnames of Korea, China and Japan are few and come first.

use std::ops::Range;
use std::sync::LazyLock;

use crate::pattern::Regex;

const KOREAN: &str = "김이박최정강조윤장임한오서신권황안송류전홍고문양손배백허유남심노하곽성차주우구민진지엄채원천방공현함변염여추도소석선설마길연위표명기반라왕금옥육인맹제모탁국어은편용";
const CHINESE: &str = "王李张張刘劉陈陳杨楊黄黃赵趙吴吳周徐孙孫马馬朱胡郭何高林罗羅郑鄭梁谢謝宋唐许許韩韓冯馮邓鄧曹彭曾肖萧蕭田董袁潘于蒋蔣蔡余杜叶葉程苏蘇魏吕呂丁任沈姚卢盧姜崔钟鍾谭譚陆陸汪范廖石金贾賈夏韦韋付方白邹鄒孟熊秦邱江尹薛闫段雷侯龙龍史陶黎贺賀顾顧毛郝龚龔邵万萬钱錢严嚴洪莫孔";
/// The most frequent surnames of Japan, all of two characters or more.
#[rustfmt::skip]
const JAPANESE: &[&str] = &[
    "佐藤", "鈴木", "高橋", "田中", "伊藤", "渡辺", "渡邊", "山本", "中村", "小林", "加藤", "吉田", "山田", "佐々木", "山口", "松本", "井上", "木村", "斎藤", "斉藤", "清水", "山崎", "阿部", "池田", "橋本", "石川", "山下", "小川", "石井", "長谷川", "後藤", "岡田",
    "近藤", "前田", "藤田", "遠藤", "青木", "坂本", "村上", "太田", "藤井", "金子", "西村", "福田", "三浦", "藤原", "岡本", "松田", "中川", "中野", "原田", "小野", "田村", "竹内", "中山", "和田", "石田", "森田", "上田", "内田", "柴田", "酒井", "宮崎", "横山", "高木", "安藤",
    "宮本", "大野", "小島", "谷口", "工藤", "今井", "高田", "丸山", "増田", "杉山", "村田", "大塚", "新井", "小山", "平野", "藤本", "河野", "上野", "野口", "武田", "松井", "千葉", "菅原", "岩崎", "木下", "久保", "松尾", "野村", "佐野", "菊地", "渡部", "大西", "石原",
];

struct Patterns {
    hangul: Regex,
    han: Regex,
    kana: Regex,
    words: Regex,
    cased: Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    Some(Patterns {
        hangul: Regex::new(r"\p{Hangul}{2,4}").ok()?,
        han: Regex::new(r"\p{Han}[\p{Han}々]{1,3}(?:[ \u{3000}]\p{Han}[\p{Han}\p{Hiragana}]{0,2})?").ok()?,
        kana: Regex::new(r"[\p{Katakana}ー]{2,8}[ \u{3000}・][\p{Katakana}ー]{2,8}").ok()?,
        words: Regex::new(
            r"\p{Cyrillic}[\p{Cyrillic}'’-]+(?: \p{Cyrillic}[\p{Cyrillic}'’-]+){1,2}|\p{Arabic}{2,}(?: \p{Arabic}{2,}){1,3}|\p{Greek}{2,}(?: \p{Greek}{2,}){1,2}|\p{Hebrew}{2,}(?: \p{Hebrew}{2,}){1,2}",
        )
        .ok()?,
        cased: Regex::new(
            r"(?:[А-ЯІЇЄҐ][а-яёіїєґ'’-]+|[Α-Ω][α-ωάέήίόύώς]+)(?: (?:[А-ЯІЇЄҐ][а-яёіїєґ'’-]+|[Α-Ω][α-ωάέήίόύώς]+)){1,2}",
        )
        .ok()?,
    })
});

/// Names of `text` written in another script than the rest.
pub(crate) fn names(text: &str) -> Vec<Range<usize>> {
    let Some(patterns) = PATTERNS.as_ref().filter(|_| !text.is_ascii()) else {
        return Vec::new();
    };
    let letters = || text.chars().filter(|c| c.is_alphabetic());
    let latin = letters().filter(|c| *c < '\u{250}').count();
    let foreign = 3 * latin < 2 * letters().count();
    let alone = |range: &Range<usize>| {
        let same = |c: char| c.is_alphabetic() && c > '\u{370}';
        !text[..range.start].ends_with(same) && !text[range.end..].starts_with(same)
    };
    let mut found = Vec::new();
    // Two capitalised words say a name in a Russian or a Greek text too.
    for m in patterns.cased.find_iter(text).filter(|_| foreign) {
        let starts = text[..m.start()].trim_end().ends_with(['.', '!', '?']) || m.start() == 0;
        if alone(&m.range()) && !starts {
            found.push(m.range());
        }
    }
    if foreign {
        return found;
    }
    for m in patterns.hangul.find_iter(text) {
        let value = m.as_str();
        let title = ["씨", "님"].iter().any(|title| value.ends_with(title));
        let name = value.chars().next().is_some_and(|c| KOREAN.contains(c));
        let size = value.chars().count();
        // The title of somebody follows his name after a comma or a space.
        if alone(&m.range())
            && name
            && (size == 3 || title || size == 2 && is_cell(text, &m.range()))
        {
            found.push(m.range());
        }
    }
    for m in patterns.han.find_iter(text) {
        let value = m.as_str();
        let first = value.split([' ', '\u{3000}']).next().unwrap_or_default();
        let japanese = JAPANESE.iter().any(|name| value.starts_with(name))
            && (value.contains([' ', '\u{3000}']) || value.chars().count() <= 5);
        let chinese = value.chars().next().is_some_and(|c| CHINESE.contains(c))
            && (2..=3).contains(&value.chars().count())
            && first == value;
        if alone(&m.range()) && (japanese || chinese) {
            found.push(m.range());
        }
    }
    for m in patterns.kana.find_iter(text) {
        if alone(&m.range()) {
            found.push(m.range());
        }
    }
    for m in patterns.words.find_iter(text) {
        let capitals = m
            .as_str()
            .split(' ')
            .all(|word| word.chars().next().is_some_and(|c| !c.is_lowercase()));
        let quoted = text[m.end()..].starts_with(['»', '"', '”', '?', '!']);
        if capitals && !quoted {
            found.push(m.range());
        }
    }
    found
}

/// Whether punctuation stands on both sides.
fn is_cell(text: &str, range: &Range<usize>) -> bool {
    let sign = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    sign(text[..range.start].trim_end().chars().next_back())
        && sign(text[range.end..].trim_start().chars().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stand_out_of_a_latin_text() {
        for (text, values) in [
            (
                "shared a form with 박서연 (Park Seo-yeon), resident",
                &["박서연"][..],
            ),
            (
                "Expense report from Osaka, please check it: \"山田 健太 / ヤマダ ケンタ, 新幹線 ¥14,720\"",
                &["山田 健太", "ヤマダ ケンタ"],
            ),
            ("notre fournisseur 王小明 veut une facture", &["王小明"]),
            ("la facture est au nom de خالد المنصوري, il habite ici", &["خالد المنصوري"]),
            ("signed by Ольга Петренко yesterday", &["Ольга Петренко"]),
            ("what does 안녕하세요 mean in a letter", &[]),
            ("the word 新幹線 means bullet train", &[]),
            ("plain text", &[]),
        ] {
            let found: Vec<&str> = names(text).into_iter().map(|r| &text[r]).collect();
            assert_eq!(found, values, "{text}");
        }
    }
}
