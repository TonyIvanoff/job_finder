//! Query / skill input parser (spec §8.1, plan tasks 1.3.1–1.3.3).
//!
//! One parser feeds both `keywords` (max 25) and `profile.custom_skills`
//! (max 60). Task 1.3.1 is the **splitting stage**: separators (whitespace,
//! `,`, `;`) and quoted phrases. Space collapsing, case-insensitive dedupe,
//! the 60-char truncation, the max cap and the `UNCLOSED_QUOTE` / `OVER_MAX`
//! warnings come with task 1.3.2; the display form (multi-word items in
//! quotes) with task 1.3.3.
//!
//! Pure functions only — no I/O, no clock (CLAUDE.md "Code").

/// The raw result of splitting the query/skill text (task 1.3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitItems {
    /// The extracted items, in text order. Whitespace inside an item is
    /// preserved exactly as typed — collapsing and trimming are task 1.3.2.
    /// Empty slices (`""`, a stray `,,`) never appear.
    pub items: Vec<String>,
    /// True when at least one quoted phrase was never closed. An unclosed
    /// opener swallows the rest of the text into its item (old-app
    /// behaviour). Task 1.3.2 surfaces this as the `UNCLOSED_QUOTE` warning.
    pub unclosed_quote: bool,
}

/// Split the query/skill text into raw items (spec §8.1, task 1.3.1) — the
/// splitting stage of the old app's `parseKeywords` (ui.html), ported as-is:
///
/// - **Separators**: whitespace, `,`, `;` — skipped.
/// - **Quoted phrases** are one item: the opener (`"`, `“`, `„`, `«`, `‟`)
///   scans to the first of its closers ([`quote_closers`]); every opener also
///   accepts a straight `"`. An unclosed opener sets
///   [`SplitItems::unclosed_quote`].
/// - **Bare words** run to the next separator or quote opener — so a quote
///   mid-token starts a phrase (`abc"def gh"` → `abc`, `def gh`).
pub fn split_items(text: &str) -> SplitItems {
    let chars: Vec<char> = text.chars().collect();
    let mut items: Vec<String> = Vec::new();
    let mut unclosed_quote = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if is_separator(c) {
            i += 1;
            continue;
        }
        if let Some(closers) = quote_closers(c) {
            // A quoted phrase is one item (spec §8.1). The scan stops at the
            // FIRST closer; an unclosed opener swallows the rest of the text.
            let mut j = i + 1;
            while j < chars.len() && !closers.contains(&chars[j]) {
                j += 1;
            }
            if j >= chars.len() {
                unclosed_quote = true;
            }
            push_item(&mut items, &chars[i + 1..j]);
            i = j + 1;
            continue;
        }
        // A bare word: everything up to the next separator or quote opener.
        let mut j = i;
        while j < chars.len() && !is_separator(chars[j]) && quote_closers(chars[j]).is_none() {
            j += 1;
        }
        push_item(&mut items, &chars[i..j]);
        i = j;
    }
    SplitItems { items, unclosed_quote }
}

/// The characters that close a phrase opened by `c`, or `None` when `c` does
/// not open a phrase — the old ui.html `Q_OPEN` / `Q_CLOSE` tables:
///
/// | opener | closers     | style               |
/// |--------|-------------|---------------------|
/// | `"`    | `"`         | straight            |
/// | `“`    | `”` `"`     | typographic (EN/RU) |
/// | `„`    | `“` `”` `"` | Lithuanian „…“      |
/// | `«`    | `»` `"`     | guillemets          |
/// | `‟`    | `”` `"`     | reversed-high       |
///
/// The old app appended `'"'` to every closer set (`Q_CLOSE[ch] + '"'`), so a
/// straight `"` closes any phrase — kept as-is.
fn quote_closers(c: char) -> Option<&'static [char]> {
    match c {
        '"' => Some(&['"']),
        '“' => Some(&['”', '"']),
        '„' => Some(&['“', '”', '"']),
        '«' => Some(&['»', '"']),
        '‟' => Some(&['”', '"']),
        _ => None,
    }
}

/// A separator: whitespace, `,` or `;` — the old app's `/[\s,;]/` class. JS's
/// `\s` is Unicode White_Space plus U+FEFF (BOM); Rust's `is_whitespace`
/// covers White_Space but not the BOM, so the BOM is added explicitly (and
/// Rust also counts U+0085 NEL as whitespace, which JS does not — a harmless
/// superset).
fn is_separator(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}' || c == ',' || c == ';'
}

/// Append a non-empty slice as an item; empty slices (an empty `""`, an
/// unclosed opener at the very end) produce nothing — the old app's
/// `if (w && …)` guard.
fn push_item(items: &mut Vec<String>, chars: &[char]) {
    if chars.is_empty() {
        return;
    }
    items.push(chars.iter().collect());
}

#[cfg(test)]
mod tests {
    // Test panics are fine here; the workspace denies `unwrap`/`expect` in
    // library code only.
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// Separators: whitespace (spaces, tabs, newlines, NBSP), `,` and `;`;
    /// runs of separators produce no items.
    #[test]
    fn splits_on_whitespace_comma_semicolon() {
        let r = split_items("project manager, developer; analyst");
        assert_eq!(r.items, ["project", "manager", "developer", "analyst"]);
        assert!(!r.unclosed_quote);
        assert_eq!(split_items("a\tb\nc").items, ["a", "b", "c"]);
        assert_eq!(split_items("a\u{00a0}b").items, ["a", "b"]); // NBSP is whitespace
        assert_eq!(split_items("rust,,;;  manager").items, ["rust", "manager"]);
    }

    /// Every quote style of spec §8.1 / the plan is one item.
    #[test]
    fn each_quote_style_is_one_item() {
        assert_eq!(split_items("\"project manager\"").items, ["project manager"]); // straight
        assert_eq!(split_items("“project manager”").items, ["project manager"]); // typographic
        assert_eq!(split_items("„project manager“").items, ["project manager"]); // Lithuanian „…“
        assert_eq!(split_items("«project manager»").items, ["project manager"]); // guillemets
        assert_eq!(split_items("‟project manager”").items, ["project manager"]); // reversed-high
    }

    /// Phrases mix with bare words and every separator kind in one input.
    #[test]
    fn phrases_mix_with_words_and_separators() {
        let r = split_items("rust, \"it project manager\"; „service desk team lead“ «dev» x");
        assert_eq!(
            r.items,
            ["rust", "it project manager", "service desk team lead", "dev", "x"]
        );
        assert!(!r.unclosed_quote);
    }

    /// The old app appended `'"'` to every closer set: a straight `"` closes
    /// any phrase, and `„` also closes with `”` (its third variant).
    #[test]
    fn straight_quote_closes_any_phrase() {
        assert_eq!(
            split_items("“service desk team lead\"").items,
            ["service desk team lead"]
        );
        assert_eq!(split_items("«dev\"").items, ["dev"]);
        assert_eq!(
            split_items("„service desk team lead”").items,
            ["service desk team lead"]
        );
        assert_eq!(split_items("‟dev\"").items, ["dev"]);
    }

    /// An unclosed opener sets the flag and swallows the rest of the text;
    /// a lone opener at the very end yields no item but still sets the flag.
    #[test]
    fn unclosed_quote_swallows_the_rest() {
        let r = split_items("manager, «it project manager");
        assert_eq!(r.items, ["manager", "it project manager"]);
        assert!(r.unclosed_quote);

        let r = split_items("\"open quote");
        assert_eq!(r.items, ["open quote"]);
        assert!(r.unclosed_quote);

        let r = split_items("rust «");
        assert_eq!(r.items, ["rust"]);
        assert!(r.unclosed_quote);

        assert!(!split_items("rust «dev» manager").unclosed_quote);
        assert!(!split_items("").unclosed_quote);
    }

    /// The closer scan stops at the FIRST closer, so a quote inside a phrase
    /// ends it and the tail becomes bare words / a new unclosed phrase — the
    /// old app's behaviour, kept as-is. A bare word also stops at a quote
    /// opener mid-token.
    #[test]
    fn inner_quote_ends_the_phrase() {
        let r = split_items("«a \"b\" c»");
        assert_eq!(r.items, ["a ", "b", " c»"]); // raw slices, spaces preserved
        assert!(r.unclosed_quote); // the trailing » never got its opening «
        assert_eq!(split_items("abc\"def gh\"").items, ["abc", "def gh"]);
    }

    /// Items are RAW until task 1.3.2: whitespace inside survives as typed,
    /// a whitespace-only phrase is a non-empty item for now, and empty slices
    /// (`""`, `,,`, an unclosed opener at the very end) never become items.
    #[test]
    fn items_are_raw_and_empty_slices_drop() {
        let r = split_items("\"  it   project  manager \"");
        assert_eq!(r.items, ["  it   project  manager "]);
        assert_eq!(split_items("\"  \"").items, ["  "]);
        assert!(split_items(",,;  ").items.is_empty());
        assert!(split_items("\"\" «»").items.is_empty());
        assert!(split_items("").items.is_empty());
    }
}
