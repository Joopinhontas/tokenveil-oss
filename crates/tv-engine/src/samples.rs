//! Generated values for rule examples. Literal secrets in the sources would be
//! refused by secret scanners, rightly, so examples describe their shape.

/// Replaces `{w20}` by 20 letters and digits, `{h}` hexadecimal, `{d}` digits,
/// `{A}` uppercase letters and digits, `{a}` lowercase letters and digits,
/// `{p}` a password with symbols, `{-}` dashes.
pub(crate) fn expand(template: &str) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        match tail
            .find('}')
            .and_then(|end| Some((generate(&tail[..end])?, end)))
        {
            Some((value, end)) => {
                out.push_str(&value);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('{');
                rest = tail;
            }
        }
    }
    out + rest
}

fn generate(spec: &str) -> Option<String> {
    let alphabet = match spec.chars().next()? {
        'w' => "qZ7xK2mWb9RtLc4VnYp6HsGd3JfTe8UaEkM5Sj",
        'h' => "9f3a7c0e5b1d8246",
        'd' => "7391504826",
        'A' => "K7QZ2MWXB9RTLC4VNY6HSGD3JF",
        'a' => "q7zx2kmwb9rtlc4vny6hsgd3jf",
        '-' => "-",
        'p' => "qW7!zR?2k%Lm9*Tx&4",
        _ => return None,
    };
    let length: usize = spec[1..].parse().ok()?;
    Some(alphabet.chars().cycle().take(length).collect())
}
