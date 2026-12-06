//! Shared i18n tables (CLAUDE.md "i18n").
//!
//! The three JSON files in the repository's `i18n/` directory are compiled
//! into the binary with `include_str!`. The UI loads the same files through
//! Vite (`ui/src/lib/i18n.ts`), so there is exactly one source of truth per
//! language.
//!
//! Rules:
//! - Every user-visible string exists in **all three** tables; English is the
//!   default and the fallback for missing keys.
//! - Stored values (skill-group names, flags, pause statuses) are English
//!   keys and are translated at display time.
//! - The full ~190-key port happens in Phase 10; this module already provides
//!   the lookup machinery (`t`, dotted paths, `{param}` substitution, en
//!   fallback).

use serde_json::Value;

/// The three interface languages, in display order.
pub const LANGUAGES: [&str; 3] = ["en", "lt", "ru"];

/// The English table, compiled in (default and fallback language).
const EN_JSON: &str = include_str!("../../../i18n/en.json");
/// The Lithuanian table, compiled in.
const LT_JSON: &str = include_str!("../../../i18n/lt.json");
/// The Russian table, compiled in.
const RU_JSON: &str = include_str!("../../../i18n/ru.json");

/// Parse the whole table for a language code.
///
/// Returns `None` for an unknown code. The tables are compiled in, so a parse
/// failure means a broken committed file, not bad user input; CI catches it
/// (Phase 10 parity check).
pub fn table(lang: &str) -> Option<Value> {
    let json = match lang {
        "en" => EN_JSON,
        "lt" => LT_JSON,
        "ru" => RU_JSON,
        _ => return None,
    };
    serde_json::from_str(json).ok()
}

/// Follow a dotted key path (`"notifications.scan_done"`) through a JSON value.
fn lookup<'a>(value: &'a Value, dotted: &str) -> Option<&'a str> {
    let mut current = value;
    for part in dotted.split('.') {
        current = current.get(part)?;
    }
    current.as_str()
}

/// Translate `key` for `lang`, falling back to English, then to the key
/// itself. `{name}` placeholders are replaced from `params`.
///
/// Returns `Cow`-free `String`; callers on hot paths can cache.
pub fn t(lang: &str, key: &str, params: &[(&str, &str)]) -> String {
    let primary = table(lang);
    let fallback = table("en");
    let value = primary
        .as_ref()
        .and_then(|tbl| lookup(tbl, key))
        .or_else(|| fallback.as_ref().and_then(|tbl| lookup(tbl, key)))
        .unwrap_or(key);
    substitute(value, params)
}

/// Replace `{name}` placeholders in `text` from `params`; unknown names and
/// unclosed braces stay verbatim.
fn substitute(text: &str, params: &[(&str, &str)]) -> String {
    if params.is_empty() || !text.contains('{') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        match rest[start..].find('}') {
            Some(end) => {
                let name = &rest[start + 1..start + end];
                match params.iter().find(|(k, _)| *k == name) {
                    Some((_, value)) => out.push_str(value),
                    None => out.push_str(&rest[start..start + end + 1]),
                }
                rest = &rest[start + end + 1..];
            }
            // Unclosed brace: copy the rest verbatim.
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_three_tables_parse() {
        for lang in LANGUAGES {
            assert!(table(lang).is_some(), "table {lang} must parse");
        }
        assert!(table("de").is_none(), "unknown language has no table");
    }

    #[test]
    fn missing_key_falls_back_to_the_key_itself() {
        // Tables are still empty skeletons in Phase 0.
        assert_eq!(t("en", "app.not_there", &[]), "app.not_there");
    }

    #[test]
    fn placeholder_substitution() {
        assert_eq!(
            substitute("{shown} matching jobs, {new} new", &[("shown", "3"), ("new", "1")]),
            "3 matching jobs, 1 new"
        );
        // Unknown params are left untouched; unclosed braces are verbatim.
        assert_eq!(substitute("hi {name}", &[("other", "x")]), "hi {name}");
        assert_eq!(substitute("broken {", &[]), "broken {");
    }
}
