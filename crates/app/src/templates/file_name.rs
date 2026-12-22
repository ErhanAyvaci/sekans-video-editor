//! Turns template names into file names and back.
//!
//! Characters that Windows does not allow become `%` and their number, so every name survives.

/// Longest name of a template, in characters.
pub const MAX_CHARS: usize = 40;

const EXTENSION: &str = ".json";

/// `None` if nothing but spaces is left.
pub fn encode(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let mut file = String::new();
    let last = name.chars().count() - 1;
    for (index, c) in name.chars().enumerate() {
        let is_forbidden = c.is_ascii_control() || r#"<>:"/\|?*%"#.contains(c);
        // Windows drops dots at the end, and has devices that look like files.
        let is_swallowed = c == '.' && index == last;
        let is_device = index == 0 && is_device(name);
        if is_forbidden || is_swallowed || is_device {
            file.push_str(&format!("%{:02X}", u32::from(c)));
        } else {
            file.push(c);
        }
    }
    file.push_str(EXTENSION);
    Some(file)
}

/// `None` if it is not the name of a template. Files may also be put there by hand.
pub fn decode(file: &str) -> Option<String> {
    let split = file.len().checked_sub(EXTENSION.len())?;
    let (stem, extension) = file.split_at_checked(split)?;
    if stem.is_empty() || !extension.eq_ignore_ascii_case(EXTENSION) {
        return None;
    }
    let mut name = String::new();
    let mut rest = stem;
    while let Some(c) = rest.chars().next() {
        let code = rest
            .strip_prefix('%')
            .and_then(|rest| rest.get(..2))
            .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|digits| u8::from_str_radix(digits, 16).ok())
            .filter(u8::is_ascii);
        if let Some(code) = code {
            name.push(char::from(code));
            rest = &rest[3..];
        } else {
            name.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    Some(name)
}

fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) {
        return true;
    }
    let number = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    number.is_some_and(|number| {
        let mut chars = number.chars();
        matches!(chars.next(), Some('0'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_survives_as_an_allowed_file_name() {
        let names = [
            "Klasik 6 Kol",
            "Çılgın ğüşıöç İ 🎯",
            "10/10?",
            r#"<a>:"b"\|*"#,
            "%41 yüzde %",
            "nokta.",
            "...",
            "CON",
            "nul.txt",
            "Com1",
            "LPT².x",
            "satır\nsonu",
            "a.json",
        ];
        for name in names {
            let file = encode(name).unwrap();
            assert_eq!(decode(&file).as_deref(), Some(name), "{file}");
            assert!(
                !file
                    .chars()
                    .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
            );
            let stem = file.strip_suffix(EXTENSION).unwrap();
            assert!(!stem.ends_with('.') && !is_device(stem), "{file}");
        }
        assert_eq!(encode("Konsol").unwrap(), "Konsol.json");
        assert_eq!(encode("  iki yan  ").unwrap(), "iki yan.json");
        assert_eq!((encode(""), encode("  \t ")), (None, None));
    }

    #[test]
    fn the_longest_name_fits_into_a_file_name() {
        let file = encode(&"?".repeat(MAX_CHARS)).unwrap();
        // Room for the ending of a temporary file.
        assert!(file.len() < 200);
    }

    #[test]
    fn files_made_by_hand_are_understood_too() {
        assert_eq!(decode("Benim.JSON").as_deref(), Some("Benim"));
        assert_eq!(decode("%zz %4 %C3.json").as_deref(), Some("%zz %4 %C3"));
        assert_eq!(decode("%ğ.json").as_deref(), Some("%ğ"));
        for other in ["notlar.txt", ".json", "json", "", "ğğğ", "x.json.12.tmp"] {
            assert_eq!(decode(other), None, "{other}");
        }
    }
}
