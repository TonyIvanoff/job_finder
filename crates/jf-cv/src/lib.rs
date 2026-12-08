//! # jf-cv
//!
//! CV text extraction per format (PDF, DOCX, ODT, RTF, TXT/MD; binary `.doc`
//! is rejected — plan D6), the rule-based CV parser and the profile-patch
//! builder (spec §7).
//!
//! The parsing parts stay pure: extracted text in, structured profile out.

pub mod data;
pub mod extract;
pub mod parse;
pub mod profile;
pub mod store;
