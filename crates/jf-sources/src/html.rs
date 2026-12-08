//! HTML text helpers shared by the parsers (spec §3.3, §3.4): the text
//! chunks of an element, and HTML → plain text for descriptions.

use scraper::{ElementRef, Html, Node};

/// Elements whose text is never shown.
const SKIP: &[&str] = &["script", "style", "noscript", "template", "svg"];

/// Elements that start a new line in plain text.
const BLOCK: &[&str] = &[
    "p",
    "div",
    "br",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "tr",
    "table",
    "section",
    "article",
    "header",
    "footer",
    "blockquote",
    "pre",
    "dd",
    "dt",
    "hr",
];

/// Elements followed by a blank line in plain text.
const PARAGRAPH: &[&str] = &[
    "p",
    "ul",
    "ol",
    "table",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
];

/// Marks a paragraph end in the raw text (a control char never in HTML text).
const PARA: char = '\u{1}';

/// The non-empty text pieces inside an element, in document order, each
/// with whitespace collapsed (spec §3.3 "first text chunk").
pub fn text_chunks(el: ElementRef<'_>) -> Vec<String> {
    text_chunks_skipping(el, &[])
}

/// Like [`text_chunks`], but text inside an element with any of the given
/// classes (site widgets such as a salary calculator) is skipped.
pub fn text_chunks_skipping(el: ElementRef<'_>, classes: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for node in el.descendants() {
        if let Node::Text(t) = node.value() {
            let hidden = node.ancestors().any(|a| {
                a.value()
                    .as_element()
                    .is_some_and(|e| SKIP.contains(&e.name()) || e.classes().any(|c| classes.contains(&c)))
            });
            if hidden {
                continue;
            }
            let s = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if !s.is_empty() {
                out.push(s);
            }
        }
    }
    out
}

/// Plain text of an HTML fragment: block elements become line breaks,
/// whitespace collapses within lines, blank lines collapse to one, scripts
/// and styles are dropped.
pub fn html_to_text(html: &str) -> String {
    let doc = Html::parse_fragment(html);
    element_text(doc.root_element(), &[])
}

/// Plain text of an element, as [`html_to_text`], also leaving out the
/// elements named in `skip` (e.g. `nav`, `footer`).
pub fn element_text(el: ElementRef<'_>, skip: &[&str]) -> String {
    let mut raw = String::new();
    walk(el, skip, &mut raw);
    let mut out = String::new();
    let mut blank = false;
    for line in raw.lines() {
        if line.contains(PARA) {
            blank = !out.is_empty();
        }
        let l = line.replace(PARA, " ").split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank { "\n\n" } else { "\n" });
        }
        out.push_str(&l);
        blank = false;
    }
    out
}

/// Repair UTF-8 that was decoded as Latin-1 somewhere upstream (Remote OK
/// sends `’` as `â\u{80}\u{99}`, a no-break space as `Â\u{a0}`): each run
/// of a lead char U+00C2–U+00F4 followed by continuation chars
/// U+0080–U+00BF is turned back into bytes and kept decoded only if it is
/// valid UTF-8. Everything else is left as it is, so real accented letters
/// survive.
pub fn fix_mojibake(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let need = match u32::from(c) {
            0xC2..=0xDF => 1,
            0xE0..=0xEF => 2,
            0xF0..=0xF4 => 3,
            _ => 0,
        };
        if need > 0 && i + need < chars.len() + 1 {
            let run = &chars[i..(i + 1 + need).min(chars.len())];
            let cont = run.len() == need + 1 && run[1..].iter().all(|&x| (0x80..=0xBF).contains(&u32::from(x)));
            if cont {
                let bytes: Vec<u8> = run.iter().filter_map(|&x| u8::try_from(u32::from(x)).ok()).collect();
                if let Ok(fixed) = std::str::from_utf8(&bytes) {
                    out.push_str(fixed);
                    i += need + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Append an element's text to `out`, with newlines around blocks; elements
/// in [`SKIP`] or `skip` are left out.
fn walk(el: ElementRef<'_>, skip: &[&str], out: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) => {
                let name = e.name();
                if SKIP.contains(&name) || skip.contains(&name) {
                    continue;
                }
                let block = BLOCK.contains(&name);
                if block {
                    out.push('\n');
                }
                if name == "li" {
                    out.push_str("• ");
                }
                if let Some(c) = ElementRef::wrap(child) {
                    walk(c, skip, out);
                }
                if block {
                    out.push('\n');
                }
                if PARAGRAPH.contains(&name) {
                    out.push(PARA);
                    out.push('\n');
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use scraper::Selector;

    #[test]
    fn chunks() {
        let doc = Html::parse_fragment(
            "<a><h3> Projektų  vadovas </h3><span>Acme</span><script>x()</script><span> </span><b>1600-2600</b> €</a>",
        );
        let a = doc.select(&Selector::parse("a").unwrap()).next().unwrap();
        assert_eq!(text_chunks(a), ["Projektų vadovas", "Acme", "1600-2600", "€"]);
        let doc = Html::parse_fragment("<a>Job<div class=\"x calc\"><b>Skaičiuoti</b></div> end</a>");
        let a = doc.select(&Selector::parse("a").unwrap()).next().unwrap();
        assert_eq!(text_chunks_skipping(a, &["calc"]), ["Job", "end"]);
    }

    #[test]
    fn mojibake() {
        assert_eq!(
            fix_mojibake("CFRA\u{e2}\u{80}\u{99}s company\u{c2}\u{a0}x"),
            "CFRA\u{2019}s company\u{a0}x"
        );
        assert_eq!(fix_mojibake("café, Vadovė, naïve, ¿qué?"), "café, Vadovė, naïve, ¿qué?");
        assert_eq!(fix_mojibake("emoji \u{f0}\u{9f}\u{9a}\u{80}!"), "emoji 🚀!");
        assert_eq!(
            fix_mojibake("end \u{e2}\u{80}"),
            "end \u{e2}\u{80}",
            "truncated run left alone"
        );
        assert_eq!(fix_mojibake(""), "");
    }

    #[test]
    fn to_text() {
        let t = html_to_text(
            "<p style=\"x\">The <b>weaponization</b>  of AI</p><p>Second</p><ul><li>One</li><li>Two &amp; three</li></ul>\
             <style>.a{}</style>Tail<br>line",
        );
        assert_eq!(
            t,
            "The weaponization of AI\n\nSecond\n\n• One\n• Two & three\n\nTail\nline"
        );
        assert_eq!(html_to_text("plain text"), "plain text");
        assert_eq!(html_to_text(""), "");
    }
}
