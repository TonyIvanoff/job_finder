//! CV text extraction (spec §7.1, plan task 5.1): PDF, DOCX, ODT, RTF, TXT
//! and MD with no OS tools. Binary `.doc` is refused (D6). Pure: bytes in,
//! text out.
//!
//! The extracted text is never logged (CLAUDE.md "Security").

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use std::io::{Cursor, Read};

/// Largest accepted CV file (spec §7.1).
pub const MAX_CV_BYTES: usize = 10 * 1024 * 1024;

/// Fewest characters of text a CV must give (spec §7.1).
pub const MIN_TEXT_CHARS: usize = 200;

/// Largest uncompressed XML part read from a DOCX/ODT (guards against zip bombs).
const MAX_XML_BYTES: u64 = 50 * 1024 * 1024;

/// A supported CV format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CvFormat {
    /// PDF.
    Pdf,
    /// Word 2007+.
    Docx,
    /// OpenDocument text.
    Odt,
    /// Rich Text Format.
    Rtf,
    /// Plain text.
    Txt,
    /// Markdown.
    Md,
}

impl CvFormat {
    /// The file extension, lowercase, as stored (`cv/cv.<ext>`).
    pub fn ext(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Odt => "odt",
            Self::Rtf => "rtf",
            Self::Txt => "txt",
            Self::Md => "md",
        }
    }

    /// Every supported format.
    pub const ALL: [CvFormat; 6] = [Self::Pdf, Self::Docx, Self::Odt, Self::Rtf, Self::Txt, Self::Md];
}

/// Why a CV was refused. `code()` gives the UI code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExtractError {
    /// Not one of PDF, DOCX, DOC, RTF, ODT, TXT, MD.
    #[error("unsupported file type `{0}`")]
    Unsupported(String),
    /// Binary Word `.doc`: save as DOCX or PDF (D6).
    #[error("binary .doc files are not supported")]
    DocUnsupported,
    /// Empty file.
    #[error("the file is empty")]
    Empty,
    /// Over 10 MB.
    #[error("the file is larger than 10 MB")]
    TooLarge,
    /// Under 200 characters of text: probably a scanned image.
    #[error("too little text ({0} characters)")]
    ScannedOrEmpty(usize),
    /// The file could not be read as its format.
    #[error("cannot read the file: {0}")]
    Unreadable(String),
}

impl ExtractError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unsupported(_) => "UNSUPPORTED_FORMAT",
            Self::DocUnsupported => "DOC_UNSUPPORTED",
            Self::Empty => "EMPTY_FILE",
            Self::TooLarge => "TOO_LARGE",
            Self::ScannedOrEmpty(_) => "SCANNED_OR_EMPTY",
            Self::Unreadable(_) => "CV_UNREADABLE",
        }
    }
}

/// The format from a file name's extension (case-insensitive).
pub fn format_from_name(name: &str) -> Result<CvFormat, ExtractError> {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => Ok(CvFormat::Pdf),
        "docx" => Ok(CvFormat::Docx),
        "odt" => Ok(CvFormat::Odt),
        "rtf" => Ok(CvFormat::Rtf),
        "txt" => Ok(CvFormat::Txt),
        "md" | "markdown" => Ok(CvFormat::Md),
        "doc" => Err(ExtractError::DocUnsupported),
        _ => Err(ExtractError::Unsupported(ext)),
    }
}

/// Check the file name and size, extract the text, tidy it and require at
/// least [`MIN_TEXT_CHARS`] characters.
pub fn extract_cv(name: &str, bytes: &[u8]) -> Result<(CvFormat, String), ExtractError> {
    let format = format_from_name(name)?;
    if bytes.is_empty() {
        return Err(ExtractError::Empty);
    }
    if bytes.len() > MAX_CV_BYTES {
        return Err(ExtractError::TooLarge);
    }
    let text = tidy(&extract_text(format, bytes)?);
    let chars = text.chars().filter(|c| !c.is_whitespace()).count();
    if chars < MIN_TEXT_CHARS {
        return Err(ExtractError::ScannedOrEmpty(chars));
    }
    Ok((format, text))
}

/// The raw text of a file in a known format.
pub fn extract_text(format: CvFormat, bytes: &[u8]) -> Result<String, ExtractError> {
    match format {
        CvFormat::Pdf => pdf_text(bytes),
        CvFormat::Docx => xml_text(&zip_part(bytes, "word/document.xml")?, &DOCX),
        CvFormat::Odt => xml_text(&zip_part(bytes, "content.xml")?, &ODT),
        CvFormat::Rtf => Ok(rtf_text(&String::from_utf8_lossy(bytes))),
        CvFormat::Txt | CvFormat::Md => Ok(plain_text(bytes)),
    }
}

/// Line endings unified, trailing spaces dropped, runs of blank lines cut
/// to one, trimmed.
pub fn tidy(text: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n").replace('\u{a0}', " ");
    let mut out = String::new();
    let mut blank = 0;
    for line in unified.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        out.push_str(l);
        blank = 0;
    }
    out
}

/// Text of a TXT/MD file: UTF-8 (BOM dropped) or UTF-16 with a BOM;
/// invalid bytes replaced.
pub fn plain_text(bytes: &[u8]) -> String {
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, ..] => encoding_rs::UTF_16LE.decode(bytes).0.into_owned(),
        [0xFE, 0xFF, ..] => encoding_rs::UTF_16BE.decode(bytes).0.into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Text of a PDF (encrypted ones with an empty password too). The PDF
/// library may panic on malformed files; that is caught.
fn pdf_text(bytes: &[u8]) -> Result<String, ExtractError> {
    let owned = bytes.to_vec();
    match std::panic::catch_unwind(move || pdf_extract::extract_text_from_mem(&owned)) {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(e)) => Err(ExtractError::Unreadable(e.to_string())),
        Err(_) => Err(ExtractError::Unreadable("malformed PDF".into())),
    }
}

/// One XML part of a ZIP container, size-limited.
fn zip_part(bytes: &[u8], name: &str) -> Result<String, ExtractError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| ExtractError::Unreadable(e.to_string()))?;
    let file = archive
        .by_name(name)
        .map_err(|e| ExtractError::Unreadable(format!("{name}: {e}")))?;
    let mut buf = Vec::new();
    file.take(MAX_XML_BYTES)
        .read_to_end(&mut buf)
        .map_err(|e| ExtractError::Unreadable(e.to_string()))?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Element names (qualified) that shape the text of a word-processing XML.
struct XmlDialect {
    /// Elements whose text is the document text.
    text: &'static [&'static str],
    /// Elements that end a line when closed.
    line_end: &'static [&'static str],
    /// Empty elements that are a line break.
    breaks: &'static [&'static str],
    /// Empty elements that are a tab.
    tabs: &'static [&'static str],
    /// Empty element standing for spaces (count in attribute `<name>:c`).
    spaces: Option<&'static str>,
}

/// WordprocessingML (`word/document.xml`).
const DOCX: XmlDialect = XmlDialect {
    text: &["w:t"],
    line_end: &["w:p", "w:tr"],
    breaks: &["w:br", "w:cr"],
    tabs: &["w:tab"],
    spaces: None,
};

/// OpenDocument text (`content.xml`).
const ODT: XmlDialect = XmlDialect {
    text: &["text:p", "text:h", "text:span", "text:a"],
    line_end: &["text:p", "text:h"],
    breaks: &["text:line-break"],
    tabs: &["text:tab"],
    spaces: Some("text:s"),
};

/// The `text:c` count of an ODT `<text:s>` (default 1, at most 100).
fn space_count(e: &BytesStart<'_>) -> usize {
    e.attributes()
        .flatten()
        .find(|a| AsRef::<str>::as_ref(&a.key) == "text:c")
        .and_then(|a| {
            a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .and_then(|v| v.trim().parse().ok())
        })
        .unwrap_or(1usize)
        .min(100)
}

/// Text of a word-processing XML part.
fn xml_text(xml: &str, d: &XmlDialect) -> Result<String, ExtractError> {
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut depth = 0usize; // open text elements
    let empty = |name: &str, e: &BytesStart<'_>, out: &mut String| {
        if d.breaks.contains(&name) {
            out.push('\n');
        } else if d.tabs.contains(&name) {
            out.push('\t');
        } else if d.spaces == Some(name) {
            out.push_str(&" ".repeat(space_count(e)));
        } else if d.line_end.contains(&name) {
            out.push('\n');
        }
    };
    loop {
        match reader
            .read_event()
            .map_err(|e| ExtractError::Unreadable(e.to_string()))?
        {
            Event::Start(e) => {
                let name = e.name();
                let name: &str = name.as_ref();
                if d.text.contains(&name) {
                    depth += 1;
                }
                if !d.line_end.contains(&name) {
                    empty(name, &e, &mut out);
                }
            }
            Event::Empty(e) => {
                let name = e.name();
                empty(name.as_ref(), &e, &mut out);
            }
            Event::End(e) => {
                let name = e.name();
                let name: &str = name.as_ref();
                if d.text.contains(&name) {
                    depth = depth.saturating_sub(1);
                }
                if d.line_end.contains(&name) {
                    out.push('\n');
                }
            }
            Event::Text(t) if depth > 0 => out.push_str(&t.xml10_content()),
            Event::CData(t) if depth > 0 => out.push_str(&t.xml10_content()),
            Event::GeneralRef(r) if depth > 0 => out.push_str(&entity(&r)),
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// The text of an XML entity reference (`amp`, `#39`, `#x2019`).
fn entity(name: &str) -> String {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => num.parse().ok(),
        };
        return code.and_then(char::from_u32).map(String::from).unwrap_or_default();
    }
    resolve_predefined_entity(name).unwrap_or_default().to_string()
}

/// RTF destinations whose content is not document text.
const RTF_SKIP: &[&str] = &[
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "object",
    "themedata",
    "colorschememapping",
    "latentstyles",
    "datastore",
    "xmlnstbl",
    "listtable",
    "listoverridetable",
    "rsidtbl",
    "generator",
    "header",
    "footer",
    "headerl",
    "headerr",
    "headerf",
    "footerl",
    "footerr",
    "footerf",
    "fldinst",
    "expandedcolortbl",
    "filetbl",
    "revtbl",
    "mmathPr",
    "pgdsctbl",
];

/// RTF parser state for one group.
#[derive(Debug, Clone, Copy)]
struct RtfGroup {
    /// Text in this group is dropped.
    skip: bool,
    /// Characters to skip after `\uN` (`\ucN`).
    uc: usize,
}

/// Plain text of an RTF document (own stripper, spec stack): groups,
/// control words (`\par`, `\line`, `\tab`, …), `\'hh` in the document's
/// code page (`\ansicpgN`, default 1252), `\uN` with `\ucN` fallbacks,
/// ignorable and non-text destinations skipped.
pub fn rtf_text(rtf: &str) -> String {
    let chars: Vec<char> = rtf.chars().collect();
    let mut out = String::new();
    let mut stack: Vec<RtfGroup> = Vec::new();
    let mut cur = RtfGroup { skip: false, uc: 1 };
    let mut codepage: &'static encoding_rs::Encoding = encoding_rs::WINDOWS_1252;
    let mut pending: Vec<u8> = Vec::new(); // \'hh bytes not yet decoded
    let mut to_skip = 0usize; // fallback chars after \uN
    let mut i = 0;
    let flush = |pending: &mut Vec<u8>, out: &mut String, enc: &'static encoding_rs::Encoding| {
        if !pending.is_empty() {
            out.push_str(&enc.decode_without_bom_handling(pending).0);
            pending.clear();
        }
    };
    while i < chars.len() {
        let c = chars[i];
        match c {
            '{' => {
                flush(&mut pending, &mut out, codepage);
                stack.push(cur);
                i += 1;
                // `{\*\dest …}`: ignorable destination.
                if chars.get(i) == Some(&'\\') && chars.get(i + 1) == Some(&'*') {
                    cur.skip = true;
                }
            }
            '}' => {
                flush(&mut pending, &mut out, codepage);
                cur = stack.pop().unwrap_or(cur);
                i += 1;
            }
            '\\' => {
                let next = chars.get(i + 1).copied().unwrap_or(' ');
                if next == '\'' {
                    let hex: String = chars.iter().skip(i + 2).take(2).collect();
                    i += 2 + hex.len();
                    if to_skip > 0 {
                        to_skip -= 1;
                    } else if let (false, Ok(b)) = (cur.skip, u8::from_str_radix(&hex, 16)) {
                        pending.push(b);
                    }
                    continue;
                }
                flush(&mut pending, &mut out, codepage);
                if !next.is_ascii_alphabetic() {
                    // Control symbol.
                    i += 2;
                    let text = match next {
                        '\\' | '{' | '}' => Some(next.to_string()),
                        '~' => Some(" ".into()),
                        '_' => Some("-".into()),
                        '\n' | '\r' => Some("\n".into()),
                        _ => None, // `\*`, `\-`, `\:` …
                    };
                    if let (Some(t), false) = (text, cur.skip) {
                        if to_skip > 0 {
                            to_skip -= 1;
                        } else {
                            out.push_str(&t);
                        }
                    }
                    continue;
                }
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_ascii_alphabetic() {
                    j += 1;
                }
                let word: String = chars[i + 1..j].iter().collect();
                let num_start = j;
                if j < chars.len() && chars[j] == '-' {
                    j += 1;
                }
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                let num: Option<i64> = chars[num_start..j].iter().collect::<String>().parse().ok();
                if chars.get(j) == Some(&' ') {
                    j += 1; // the delimiter space belongs to the control word
                }
                i = j;
                if RTF_SKIP.contains(&word.as_str()) {
                    cur.skip = true;
                    continue;
                }
                match word.as_str() {
                    "ansicpg" => {
                        if let Some(n) = num {
                            codepage = encoding_rs::Encoding::for_label(format!("windows-{n}").as_bytes())
                                .unwrap_or(encoding_rs::WINDOWS_1252);
                        }
                    }
                    "uc" => cur.uc = num.and_then(|n| usize::try_from(n).ok()).unwrap_or(1),
                    "u" if !cur.skip => {
                        if let Some(n) = num {
                            let code = if n < 0 { n + 65_536 } else { n };
                            if let Some(ch) = u32::try_from(code).ok().and_then(char::from_u32) {
                                out.push(ch);
                            }
                            to_skip = cur.uc;
                        }
                    }
                    "par" | "line" | "row" | "sect" | "page" if !cur.skip => out.push('\n'),
                    "tab" | "cell" if !cur.skip => out.push('\t'),
                    "emdash" if !cur.skip => out.push('—'),
                    "endash" if !cur.skip => out.push('–'),
                    "bullet" if !cur.skip => out.push('•'),
                    "lquote" if !cur.skip => out.push('‘'),
                    "rquote" if !cur.skip => out.push('’'),
                    "ldblquote" if !cur.skip => out.push('“'),
                    "rdblquote" if !cur.skip => out.push('”'),
                    _ => {}
                }
            }
            '\r' | '\n' => i += 1, // raw line breaks are not text in RTF
            _ => {
                flush(&mut pending, &mut out, codepage);
                i += 1;
                if to_skip > 0 {
                    to_skip -= 1;
                } else if !cur.skip {
                    out.push(c);
                }
            }
        }
    }
    flush(&mut pending, &mut out, codepage);
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A sample CV file (plan 5.1; fictional person).
    fn sample(ext: &str) -> Vec<u8> {
        let path = format!("{}/../../fixtures/cv/sample.{ext}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read(path).unwrap()
    }

    /// Lines every format must give.
    const MUST: &[&str] = &[
        "IT Project Manager",
        "Service Desk Team Lead",
        "German",
        "2019",
        "Vilnius",
    ];

    #[test]
    fn every_format_extracts() {
        for f in CvFormat::ALL {
            let (format, text) = extract_cv(&format!("My CV.{}", f.ext().to_uppercase()), &sample(f.ext())).unwrap();
            assert_eq!(format, f);
            for m in MUST {
                assert!(text.contains(m), "{}: missing {m}", f.ext());
            }
            assert!(!text.contains("\n\n\n"), "{}", f.ext());
        }
    }

    #[test]
    fn same_text_from_structured_formats() {
        let txt = extract_cv("a.txt", &sample("txt")).unwrap().1;
        for f in [CvFormat::Docx, CvFormat::Odt, CvFormat::Rtf] {
            let text = tidy(&extract_text(f, &sample(f.ext())).unwrap());
            assert_eq!(text, txt, "{}", f.ext());
        }
    }

    #[test]
    fn refusals() {
        assert_eq!(
            extract_cv("cv.doc", &sample("doc")).unwrap_err().code(),
            "DOC_UNSUPPORTED"
        );
        assert_eq!(
            extract_cv("cv.pages", b"x").unwrap_err(),
            ExtractError::Unsupported("pages".into())
        );
        assert_eq!(extract_cv("cv", b"x").unwrap_err().code(), "UNSUPPORTED_FORMAT");
        assert_eq!(extract_cv("cv.pdf", b"").unwrap_err().code(), "EMPTY_FILE");
        let big = vec![b'a'; MAX_CV_BYTES + 1];
        assert_eq!(extract_cv("cv.txt", &big).unwrap_err().code(), "TOO_LARGE");
        assert_eq!(
            extract_cv("cv.txt", "short text".as_bytes()).unwrap_err(),
            ExtractError::ScannedOrEmpty(9)
        );
        assert_eq!(
            extract_cv("cv.pdf", b"%PDF-1.4 garbage").unwrap_err().code(),
            "CV_UNREADABLE"
        );
        assert_eq!(extract_cv("cv.docx", b"not a zip").unwrap_err().code(), "CV_UNREADABLE");
        assert_eq!(
            extract_cv("cv.odt", &sample("docx")).unwrap_err().code(),
            "CV_UNREADABLE"
        );
    }

    #[test]
    fn plain_text_encodings() {
        assert_eq!(plain_text(b"\xEF\xBB\xBFLabas"), "Labas");
        assert_eq!(plain_text(&[0xFF, 0xFE, b'A', 0, 0x17, 0x01]), "Aė");
        assert_eq!(plain_text(&[0xFE, 0xFF, 0, b'A']), "A");
        assert_eq!(plain_text(b"a\xFFb"), "a\u{fffd}b");
    }

    #[test]
    fn rtf_details() {
        assert_eq!(
            rtf_text(r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0 Hello\par World}"),
            "Hello\nWorld"
        );
        assert_eq!(rtf_text(r"{\rtf1 a\'e8b}"), "aèb");
        assert_eq!(rtf_text(r"{\rtf1\ansi\ansicpg1257 Vadov\'eb}"), "Vadovė");
        assert_eq!(rtf_text(r"{\rtf1\uc1 Vadov\u279?\u-3?}"), "Vadovė\u{fffd}");
        assert_eq!(rtf_text(r"{\rtf1\uc2 x\u279\'3f\'3fy}"), "xėy");
        assert_eq!(
            rtf_text(r"{\rtf1{\*\generator Word;}{\info{\author Me}}Body\tab x \{y\}\\}"),
            "Body\tx {y}\\"
        );
        assert_eq!(rtf_text("{\\rtf1 one\\\ntwo\r\nthree}"), "one\ntwothree");
        assert_eq!(rtf_text(r"{\rtf1 \emdash\bullet\ldblquote q\rdblquote}"), "—•“q”");
    }

    #[test]
    fn tidy_and_xml() {
        assert_eq!(tidy("a  \r\n\r\n\r\n b\u{a0}\rc\n\n"), "a\n\n b\nc");
        let docx = r#"<w:document><w:body><w:p><w:r><w:t>A&amp;B</w:t><w:tab/><w:t>c</w:t><w:br/><w:t>d</w:t></w:r></w:p><w:p><w:r><w:t>e</w:t></w:r></w:p></w:body></w:document>"#;
        assert_eq!(xml_text(docx, &DOCX).unwrap(), "A&B\tc\nd\ne\n");
        let odt = r#"<office:text><text:h>Head</text:h><text:p>a<text:s text:c="3"/>b<text:line-break/><text:span>c</text:span></text:p><text:p/></office:text>"#;
        assert_eq!(xml_text(odt, &ODT).unwrap(), "Head\na   b\nc\n\n");
    }
}
