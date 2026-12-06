//! Spike S1 — PDF text quality.
//!
//! Runs `pdf-extract` over real-world CV PDFs (Word export, the old app's CV,
//! a LaTeX-heavy book) and cross-checks page counts / raw content streams via
//! `lopdf`. Reports: character counts, non-ASCII (diacritic) survival, and a
//! text sample so we can eyeball spacing/hyphenation quality.

use std::path::Path;

fn diacritic_count(text: &str) -> usize {
    text.chars()
        .filter(|c| !c.is_ascii() && !c.is_whitespace() && !matches!(c, '\u{2018}'..='\u{201f}' | '\u{2013}' | '\u{2014}' | '\u{2026}'))
        .count()
}

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: s1-pdf <file.pdf>...");
        std::process::exit(2);
    }
    for path in &paths {
        println!("== {path}");
        let p = Path::new(path);

        // lopdf: structure facts.
        match lopdf::Document::load(p) {
            Ok(doc) => {
                let pages = doc.get_pages();
                let mut stream_bytes = 0usize;
                let mut text_ops = 0usize;
                for (_num, page_id) in &pages {
                    let Ok(page_obj) = doc.get_object(*page_id) else {
                        continue;
                    };
                    let Ok(dict) = page_obj.as_dict() else {
                        continue;
                    };
                    let Ok(contents) = dict.get(b"Contents") else {
                        continue;
                    };
                    let stream_ids: Vec<lopdf::ObjectId> = match contents {
                        lopdf::Object::Array(arr) => arr
                            .iter()
                            .filter_map(|o| o.as_reference().ok())
                            .collect(),
                        other => match other.as_reference() {
                            Ok(id) => vec![id],
                            Err(_) => vec![],
                        },
                    };
                    for id in stream_ids {
                        let Ok(obj) = doc.get_object(id) else {
                            continue;
                        };
                        let Ok(stream) = obj.as_stream() else {
                            continue;
                        };
                        if let Ok(content) = stream.decompressed_content() {
                            stream_bytes += content.len();
                            text_ops += content
                                .windows(3)
                                .filter(|w| {
                                    *w == b"Tj "
                                        || *w == b"TJ "
                                        || *w == b"Tf "
                                        || *w == b"Td "
                                        || *w == b"T* "
                                })
                                .count();
                        }
                    }
                }
                println!(
                    "   lopdf: pages={}, content-stream-bytes={}, text-op-markers={}",
                    pages.len(),
                    stream_bytes,
                    text_ops
                );
            }
            Err(e) => println!("   lopdf: FAILED to load: {e}"),
        }

        // pdf-extract: the actual extraction.
        match pdf_extract::extract_text(p) {
            Ok(text) => {
                let chars = text.chars().count();
                println!(
                    "   pdf-extract: ok, chars={chars}, non-ascii={}",
                    diacritic_count(&text)
                );
                let sample: String = text.chars().take(300).collect();
                println!("   sample: {}", sample.replace('\n', "⏎"));
            }
            Err(e) => {
                println!("   pdf-extract: FAILED: {e}");
                // Encrypted-PDF fallback: empty user password.
                match pdf_extract::extract_text_encrypted(p, "") {
                    Ok(text) => println!(
                        "   encrypted(empty pw): ok, chars={}, non-ascii={}",
                        text.chars().count(),
                        diacritic_count(&text)
                    ),
                    Err(e2) => println!("   encrypted(empty pw): FAILED: {e2}"),
                }
            }
        }
        println!();
    }
}
