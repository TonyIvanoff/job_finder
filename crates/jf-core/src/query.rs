//! Query / skill input parser (spec §8.1, plan tasks 1.3.1–1.3.3).
//!
//! One parser feeds both `keywords` (max 25) and `profile.custom_skills`
//! (max 60): [`split_items`] (task 1.3.1) splits the raw text into items,
//! [`parse_queries`] (task 1.3.2) collapses spaces, dedupes case-insensitively,
//! truncates each item to 60 chars, caps the list at the max and raises the
//! preview warnings `UNCLOSED_QUOTE` / `OVER_MAX`, and [`display`] (task
//! 1.3.3) renders items back as field text (multi-word items in quotes).
//!
//! Pure functions only — no I/O, no clock (CLAUDE.md "Code").

use std::collections::HashSet;

/// The maximum length of a single query/skill item, in **characters** (spec §8:
/// keywords and custom skills are ≤60 chars each). The old app's
/// `w.slice(0, 60)` counted UTF-16 code units; the spec says "chars", so
/// truncation is character-based (documented in [`truncate_item`]).
const MAX_ITEM_CHARS: usize = 60;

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

/// A preview warning (spec §8.1, task 1.3.2). The old preview rendered the
/// unclosed-quote note before the over-max note; codes are stable so the UI
/// translates them (CLAUDE.md "Errors").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryWarning {
    /// A quoted phrase was never closed; the rest of the text became its item.
    UnclosedQuote,
    /// More unique items than `max`; the list was truncated to the cap.
    OverMax,
}

impl QueryWarning {
    /// The stable code sent to the UI alongside the items — the UI translates
    /// the code, never the message (CLAUDE.md "Errors").
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnclosedQuote => "UNCLOSED_QUOTE",
            Self::OverMax => "OVER_MAX",
        }
    }
}

/// The parsed query/skill list (task 1.3.2) — the old `parseKeywords` result
/// `{list, total, max, unclosed}` minus the echo of `max` (the caller knows
/// it), with the preview's two conditions turned into explicit
/// [`QueryWarning`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedQueries {
    /// Unique items after space collapse, case-insensitive dedupe and the
    /// 60-char truncation, **capped at `max`** — in input order, first wins.
    pub items: Vec<String>,
    /// The number of unique items **before** the cap — drives [`QueryWarning::OverMax`]
    /// (`total > max`), the old preview's condition.
    pub total: usize,
    /// Warnings in declaration order: [`QueryWarning::UnclosedQuote`] first,
    /// then [`QueryWarning::OverMax`].
    pub warnings: Vec<QueryWarning>,
}

/// Parse the query/skill text (spec §8.1, task 1.3.2): [`split_items`] plus
/// the old push's post-processing — collapse whitespace runs to single spaces
/// and trim, drop items that become empty, dedupe case-insensitively on the
/// **full** collapsed item (first wins — so two items differing only after
/// char 60 both survive and both truncate to the same prefix), truncate each
/// item to [`MAX_ITEM_CHARS`] chars, cap the list at `max` — and the preview
/// warnings `UNCLOSED_QUOTE` / `OVER_MAX`.
pub fn parse_queries(text: &str, max: usize) -> ParsedQueries {
    let split = split_items(text);
    let mut items: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw in &split.items {
        let item = collapse_spaces(raw);
        if item.is_empty() {
            // A whitespace-only phrase (`"  "`) collapses to nothing.
            continue;
        }
        if seen.insert(item.to_lowercase()) {
            items.push(truncate_item(&item));
        }
    }
    let total = items.len();
    let mut warnings = Vec::new();
    if split.unclosed_quote {
        warnings.push(QueryWarning::UnclosedQuote);
    }
    if total > max {
        warnings.push(QueryWarning::OverMax);
    }
    ParsedQueries {
        items: items.into_iter().take(max).collect(),
        total,
        warnings,
    }
}

/// Render items back as field text (spec §8.1 "Display back", task 1.3.3) —
/// the old app's `formatKeywords`
/// (`list.map(k => /\s/.test(k) ? `"${k}"` : k).join(" ")`): an item
/// containing whitespace is wrapped in **straight** quotes, single-word items
/// stay bare, items are joined with single spaces.
///
/// "Whitespace" is [`is_whitespace_like`], matching the module's notion (JS's
/// `\s`). Items from [`parse_queries`] are already collapsed, so the only
/// whitespace they can contain is a single space; the check stays a whitespace
/// test to mirror the old code and behave sanely on hand-built lists.
///
/// No escaping: parsed items never contain a straight `"` (every closer set
/// includes it), so a quoted item always re-parses to itself.
pub fn display(items: &[String]) -> String {
    items
        .iter()
        .map(|k| {
            if k.chars().any(is_whitespace_like) {
                format!("\"{k}\"")
            } else {
                k.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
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

/// Whitespace for the splitter and the collapser: Unicode White_Space plus
/// U+FEFF (BOM) — JS's `\s`. Rust's `is_whitespace` covers White_Space but
/// not the BOM, so the BOM is added explicitly (and Rust also counts U+0085
/// NEL as whitespace, which JS does not — a harmless superset).
fn is_whitespace_like(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// A separator: whitespace or `,` / `;` — the old app's `/[\s,;]/` class.
fn is_separator(c: char) -> bool {
    is_whitespace_like(c) || c == ',' || c == ';'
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

/// Collapse runs of whitespace to single spaces and trim — the old push's
/// `w.replace(/\s+/g, " ").trim()` in one pass. Leading whitespace never
/// emits a space (`out` is still empty) and trailing whitespace never emits
/// one (the loop ends inside the run), so the result is trimmed. "Whitespace"
/// is [`is_whitespace_like`], matching the splitter's notion.
fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if is_whitespace_like(c) {
            in_space = true;
            continue;
        }
        if in_space && !out.is_empty() {
            out.push(' ');
        }
        in_space = false;
        out.push(c);
    }
    out
}

/// Truncate an item to [`MAX_ITEM_CHARS`] **characters** (spec §8: "each
/// ≤60 chars"). The old JS `slice(0, 60)` counted UTF-16 code units, so an
/// astral character (emoji) counted twice there; the spec's "chars" wins and
/// settings validation counts characters too, so truncation is character-based.
fn truncate_item(s: &str) -> String {
    s.chars().take(MAX_ITEM_CHARS).collect()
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

    /// Space collapse + trim inside items; whitespace-only phrases drop;
    /// every separator kind mixes in one input (the plan's "mixed separators"
    /// case). Bare words never contain whitespace (the splitter breaks them
    /// at it), so collapsing only ever acts on quoted-phrase contents.
    #[test]
    fn collapses_spaces_trims_and_drops_empties() {
        let r = parse_queries("  \"it   project\",  manager \t dev\nx;  y ", 25);
        assert_eq!(r.items, ["it project", "manager", "dev", "x", "y"]);
        assert_eq!(r.total, 5);
        assert!(r.warnings.is_empty());
        // A whitespace-only phrase collapses to nothing and drops.
        assert!(parse_queries("\"  \", , ;", 25).items.is_empty());
        // A phrase's internal runs collapse too.
        assert_eq!(
            parse_queries("\"it    project   manager\"", 25).items,
            ["it project manager"]
        );
    }

    /// Case-insensitive dedupe on the **collapsed** form; the first occurrence
    /// wins. The dedupe key is the FULL item — items differing only after
    /// char 60 both survive and truncate to the same prefix (old push
    /// semantics, kept).
    #[test]
    fn dedupes_case_insensitively_first_wins() {
        let r = parse_queries("rust, RUST, RuSt", 25);
        assert_eq!(r.items, ["rust"]);
        assert_eq!(r.total, 1);
        // Dedupe happens on the collapsed form, not the raw slices: two
        // spellings of one phrase collapse to the same key.
        assert_eq!(
            parse_queries("\"it  project\", \"IT   PROJECT\"", 25).items,
            ["it project"]
        );
        let long_a = format!("{}A", "x".repeat(60));
        let long_b = format!("{}B", "x".repeat(60));
        let r = parse_queries(&format!("{long_a}, {long_b}"), 25);
        assert_eq!(r.total, 2);
        assert_eq!(r.items, ["x".repeat(60), "x".repeat(60)]);
    }

    /// Items truncate to 60 CHARACTERS (spec §8), not bytes or UTF-16 units:
    /// Lithuanian diacritics count as one char each; exactly-60 items survive
    /// untouched.
    #[test]
    fn truncates_items_to_60_characters() {
        let r = parse_queries(&"ė".repeat(80), 25);
        assert_eq!(r.items, ["ė".repeat(60)]);
        assert_eq!(parse_queries(&"a".repeat(60), 25).items, ["a".repeat(60)]);
    }

    /// The cap: at most `max` items, in order; `total` counts BEFORE the cap;
    /// `OVER_MAX` fires only when `total > max` — exactly max does not warn.
    #[test]
    fn caps_at_max_and_warns_when_over() {
        let r = parse_queries("a b c d", 2);
        assert_eq!(r.items, ["a", "b"]);
        assert_eq!(r.total, 4);
        assert_eq!(r.warnings, [QueryWarning::OverMax]);

        let r = parse_queries("a b", 2);
        assert_eq!(r.items, ["a", "b"]);
        assert_eq!(r.total, 2);
        assert!(r.warnings.is_empty());
    }

    /// An unclosed quote warns `UNCLOSED_QUOTE`; the swallowed rest still
    /// parses as an item (task 1.3.1 behaviour).
    #[test]
    fn unclosed_quote_warns() {
        let r = parse_queries("«it project manager", 25);
        assert_eq!(r.items, ["it project manager"]);
        assert_eq!(r.warnings, [QueryWarning::UnclosedQuote]);
    }

    /// Both warnings together, in declaration order (the old preview rendered
    /// the unclosed note first): a mixed-separator input with an unclosed
    /// quote and more items than the cap.
    #[test]
    fn both_warnings_in_order() {
        let r = parse_queries("rust, dev; «qa engineer", 2);
        assert_eq!(r.items, ["rust", "dev"]);
        assert_eq!(r.total, 3);
        assert_eq!(r.warnings, [QueryWarning::UnclosedQuote, QueryWarning::OverMax]);
    }

    /// The stable codes the UI translates (CLAUDE.md "Errors").
    #[test]
    fn warning_codes_are_stable() {
        assert_eq!(QueryWarning::UnclosedQuote.code(), "UNCLOSED_QUOTE");
        assert_eq!(QueryWarning::OverMax.code(), "OVER_MAX");
    }

    /// Multi-word items get wrapped in straight quotes, single-word items stay
    /// bare; items join with single spaces (old `formatKeywords`). An empty
    /// list renders as the empty string.
    #[test]
    fn display_quotes_multi_word_items() {
        let items = vec!["rust".to_string(), "it project manager".to_string(), "dev".to_string()];
        assert_eq!(display(&items), "rust \"it project manager\" dev");
        assert_eq!(display(&[]), "");
    }

    /// Round trip: `display` output re-parses to the same items — the field
    /// text stays faithful across parse → display → parse (spec §8.1 "Display
    /// back"). Also covers the quoted-phrase path end to end.
    #[test]
    fn display_round_trips_through_parse() {
        let parsed = parse_queries("rust, \"it project manager\", dev", 25);
        let shown = display(&parsed.items);
        assert_eq!(shown, "rust \"it project manager\" dev");
        assert_eq!(parse_queries(&shown, 25).items, parsed.items);
    }
}
