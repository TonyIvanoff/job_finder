//! Rule-based CV parsing (spec §7.2, data §7a, plan task 5.2). Pure: CV
//! text and the current year in, a [`CvProfile`] out.

use crate::data::{
    BASIC_MARKERS, C_LEVEL, C_LEVEL_ABBR, CITIES, EDUCATION_HEADINGS, GROUP_QUERIES, LANGUAGES, LEAD_WORDS, LT_EN,
    OTHER_HEADINGS, ROLE_NOUNS_EN, ROLE_STEMS_LT, SKIP_WORDS, TAXONOMY,
};
use jf_core::text::{find_term_cv, has_term_cv, norm};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Most job titles kept.
pub const MAX_TITLES: usize = 12;
/// Most search queries.
pub const MAX_QUERIES: usize = 7;
/// Most queries taken from titles.
const MAX_TITLE_QUERIES: usize = 4;
/// Skill groups that give queries.
const QUERY_GROUPS: usize = 3;
/// Longest line read for titles.
const MAX_TITLE_LINE: usize = 160;
/// Most words before the role noun in a title phrase (4 words in all).
const MAX_TITLE_PREFIX: usize = 3;
/// How far after a language its level is looked for.
const LEVEL_WINDOW: usize = 30;
/// Years of experience that make a CV senior.
const SENIOR_YEARS: u32 = 5;
/// Earliest year counted.
const MIN_YEAR: i32 = 1970;
/// Lines searched first for the city.
const CITY_HEAD_LINES: usize = 15;
/// Longest ending after a Lithuanian role stem (`vadov` + `as`/`ė`, not
/// `vadovavimas`).
const LT_ENDING: usize = 3;

/// One matched skill group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillHit {
    /// Group name (§7a.1).
    pub group: String,
    /// Matched terms, in taxonomy order.
    pub terms: Vec<String>,
}

/// What the CV says (spec §7.2).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CvProfile {
    /// Job titles as written, ≤ 12, first-seen order.
    pub titles: Vec<String>,
    /// Matched skill groups, most hits first.
    pub skills: Vec<SkillHit>,
    /// Language keys (§7a.3) found.
    pub languages: Vec<String>,
    /// Of those, the ones at a basic level.
    pub basic_languages: Vec<String>,
    /// Years of work experience, if any year range was found.
    pub years: Option<u32>,
    /// Senior: a lead title or ≥ 5 years.
    pub senior: bool,
    /// City (display name).
    pub city: Option<String>,
    /// Search queries, ≤ 7.
    pub queries: Vec<String>,
    /// Lithuanian title queries and their English twins (D34).
    pub query_twins: Vec<(String, String)>,
}

/// Parse a CV's text. `year` is the current year (for "present").
pub fn parse_cv(text: &str, year: i32) -> CvProfile {
    let titles = titles(text);
    let skills = skills(text);
    let (languages, basic_languages) = languages(text);
    let years = years(text, year);
    let has_lead = titles.iter().any(|t| is_lead(t));
    let senior = has_lead || years.is_some_and(|y| y >= SENIOR_YEARS);
    let mut queries: Vec<String> = Vec::new();
    let push = |q: String, list: &mut Vec<String>| {
        if !q.is_empty() && !list.contains(&q) {
            list.push(q);
        }
    };
    for t in titles.iter().filter(|t| !(senior && has_lead) || is_lead(t)) {
        if queries.len() >= MAX_TITLE_QUERIES {
            break;
        }
        push(reduce_title(t), &mut queries);
    }
    let title_queries = queries.clone();
    for hit in skills
        .iter()
        .filter_map(|h| group_query(&h.group, senior))
        .take(QUERY_GROUPS)
    {
        push(hit.to_string(), &mut queries);
    }
    for (key, _, nordic, _) in LANGUAGES {
        if *nordic && languages.iter().any(|l| l == key) {
            push((*key).to_string(), &mut queries);
        }
    }
    queries.truncate(MAX_QUERIES);
    let query_twins = title_queries
        .iter()
        .filter(|q| queries.contains(q))
        .filter_map(|q| english_twin(q).map(|en| (q.clone(), en)))
        .collect();
    CvProfile {
        titles,
        skills,
        languages,
        basic_languages,
        years,
        senior,
        city: city(text),
        queries,
        query_twins,
    }
}

/// The senior or non-senior query of a skill group, if it has one.
fn group_query(group: &str, senior: bool) -> Option<&'static str> {
    GROUP_QUERIES
        .iter()
        .find(|(g, _, _)| *g == group)
        .map(|(_, s, j)| if senior { *s } else { *j })
}

/// Whether a title is a lead title (§7a.5), C-level abbreviations included.
pub fn is_lead(title: &str) -> bool {
    LEAD_WORDS.iter().any(|w| has_term_cv(w, title)) || C_LEVEL_ABBR.iter().any(|a| has_term_cv(a, title))
}

/// One word of a line: its letters/digits core and whether a phrase may not
/// continue across it (punctuation after it).
#[derive(Debug)]
struct Token<'a> {
    /// The word without surrounding punctuation.
    core: &'a str,
    /// Punctuation (or nothing) follows that ends a phrase.
    breaks: bool,
}

/// Split a line into tokens.
fn tokens(line: &str) -> Vec<Token<'_>> {
    line.split_whitespace()
        .map(|raw| {
            let core = raw.trim_matches(|c: char| !(c.is_alphanumeric() || c == '+' || c == '#'));
            let breaks = core.is_empty() || raw.ends_with(|c: char| ",;:|()/—–-.".contains(c));
            Token { core, breaks }
        })
        .collect()
}

/// Starts with an uppercase letter.
fn capitalised(w: &str) -> bool {
    w.chars().next().is_some_and(char::is_uppercase)
}

/// An acronym such as `IT`, `HR`, `QA`.
fn acronym(w: &str) -> bool {
    w.chars().count() >= 2 && w.chars().all(|c| c.is_uppercase() || c.is_ascii_digit())
}

/// A Lithuanian role noun: a role stem plus a short ending.
fn lt_role(w: &str) -> bool {
    let n = norm(w);
    ROLE_STEMS_LT.iter().any(|s| {
        n.strip_prefix(s)
            .is_some_and(|rest| rest.chars().count() <= LT_ENDING && rest.chars().all(char::is_alphabetic))
    })
}

/// A Lithuanian modifier before a role noun: a genitive (`projektų`,
/// `aptarnavimo`, `rinkodaros`, `personalo`) or a mapped stem.
fn lt_modifier(w: &str) -> bool {
    let lower = w.to_lowercase();
    ["ų", "o", "os", "ės", "io"].iter().any(|e| lower.ends_with(e))
        || LT_EN
            .iter()
            .any(|(stem, _)| !stem.contains(' ') && norm(w).starts_with(stem))
}

/// Job titles (spec §7.2): up to 4 capitalised words ending in a role noun,
/// Lithuanian role nouns with their genitive modifiers, "Head of X",
/// C-level abbreviations; from lines ≤ 160 chars.
pub fn titles(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.chars().count() > MAX_TITLE_LINE {
            continue;
        }
        let toks = tokens(line);
        for (i, t) in toks.iter().enumerate() {
            let n = norm(t.core);
            let phrase: Option<String> = if acronym(t.core) && C_LEVEL_ABBR.contains(&n.as_str()) {
                Some(t.core.to_string())
            } else if n == "head" && capitalised(t.core) && toks.get(i + 1).is_some_and(|x| norm(x.core) == "of") {
                let rest: Vec<&str> = toks
                    .iter()
                    .skip(i + 2)
                    .take(2)
                    .take_while(|x| capitalised(x.core) || acronym(x.core))
                    .map(|x| x.core)
                    .collect();
                (!rest.is_empty()).then(|| format!("{} of {}", t.core, rest.join(" ")))
            } else {
                let en = capitalised(t.core) && ROLE_NOUNS_EN.contains(&n.as_str());
                let lt = !en && lt_role(t.core);
                (en || lt).then(|| {
                    let mut words = vec![t.core];
                    let mut k = i;
                    while k > 0 && words.len() <= MAX_TITLE_PREFIX {
                        let prev = &toks[k - 1];
                        let ok = !prev.breaks
                            && !prev.core.chars().any(|c| c.is_ascii_digit())
                            && if en {
                                capitalised(prev.core)
                            } else {
                                acronym(prev.core) || lt_modifier(prev.core)
                            };
                        if !ok {
                            break;
                        }
                        words.insert(0, prev.core);
                        k -= 1;
                    }
                    // A lone role noun counts only at the start of a line ("Buhalterė — UAB X").
                    if words.len() == 1 && i != 0 {
                        String::new()
                    } else {
                        words.join(" ")
                    }
                })
            };
            if let Some(p) = phrase.filter(|p| !p.is_empty()) {
                let key = norm(&p);
                if !seen.contains(&key) {
                    seen.push(key);
                    out.push(p);
                }
            }
        }
        if out.len() >= MAX_TITLES {
            break;
        }
    }
    out.truncate(MAX_TITLES);
    out
}

/// Whether a lowercase title word is skipped when reducing (§7a.5).
fn skipped(word: &str) -> bool {
    let n = norm(word);
    SKIP_WORDS.iter().any(|s| {
        if s.chars().count() >= 5 {
            n.starts_with(s)
        } else {
            n == *s
        }
    })
}

/// A title as a search query (spec §7.2): the C-level map, "head of X",
/// else the last two meaningful words (three for a taxonomy compound, D40),
/// lowercase.
pub fn reduce_title(title: &str) -> String {
    let n = norm(title);
    for (keys, query) in C_LEVEL {
        if keys.iter().any(|k| has_term_cv(k, &n)) {
            return (*query).to_string();
        }
    }
    let lower = title.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().filter(|w| !skipped(w)).collect();
    if n.starts_with("head of ") {
        let rest: Vec<&str> = words.iter().skip(1).take(2).copied().collect();
        return format!("head of {}", rest.join(" ")).trim().to_string();
    }
    // Keep three words when the two before the role noun are one taxonomy
    // term ("service desk lead", "supply chain manager"; D40).
    let compound = words.len() >= 3 && {
        let pair = norm(&format!("{} {}", words[words.len() - 3], words[words.len() - 2]));
        TAXONOMY.iter().any(|(_, terms)| terms.contains(&pair.as_str()))
    };
    let start = words.len().saturating_sub(if compound { 3 } else { 2 });
    words[start..].join(" ")
}

/// The English twin of a Lithuanian query (D34): words mapped in order by
/// §7a.7, unmapped words dropped; `None` if the query has no Lithuanian
/// role noun.
pub fn english_twin(query: &str) -> Option<String> {
    let words: Vec<String> = norm(query).split_whitespace().map(str::to_string).collect();
    if !words.iter().any(|w| lt_role(w)) {
        return None;
    }
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let rest = words[i..].join(" ");
        let hit = LT_EN
            .iter()
            .filter(|(stem, _)| rest.starts_with(stem))
            .max_by_key(|(stem, _)| stem.len());
        match hit {
            Some((stem, en)) => {
                out.push(en);
                i += stem.split_whitespace().count();
            }
            None => i += 1,
        }
    }
    let twin = out.join(" ");
    (!twin.is_empty() && twin != norm(query)).then_some(twin)
}

/// Matched skill groups, most hits first (taxonomy order on ties).
pub fn skills(text: &str) -> Vec<SkillHit> {
    let n = norm(text);
    let mut hits: Vec<SkillHit> = TAXONOMY
        .iter()
        .filter_map(|(group, terms)| {
            let found: Vec<String> = terms
                .iter()
                .filter(|t| has_term_cv(t, &n))
                .map(|t| (*t).to_string())
                .collect();
            (!found.is_empty()).then(|| SkillHit {
                group: (*group).to_string(),
                terms: found,
            })
        })
        .collect();
    hits.sort_by_key(|h| std::cmp::Reverse(h.terms.len()));
    hits
}

/// Languages found and the basic-level ones (spec §7.2): a basic marker
/// within 30 chars after the language, before the next `;`, `,`, `|`, `•`
/// or line end.
pub fn languages(text: &str) -> (Vec<String>, Vec<String>) {
    let n = norm(text);
    let mut known = Vec::new();
    let mut basic = Vec::new();
    for (key, stems, _, _) in LANGUAGES {
        let mut found = false;
        let mut is_basic = false;
        for stem in *stems {
            for pos in find_term_cv(stem, &n) {
                found = true;
                let after = &n[pos..];
                let word_end = after.find(|c: char| !c.is_alphanumeric()).unwrap_or(after.len());
                let window: String = after[word_end..]
                    .chars()
                    .take(LEVEL_WINDOW)
                    .take_while(|c| !";,|•\n".contains(*c))
                    .collect();
                if BASIC_MARKERS.iter().any(|m| has_term_cv(m, &window)) {
                    is_basic = true;
                }
            }
        }
        if found {
            known.push((*key).to_string());
            if is_basic {
                basic.push((*key).to_string());
            }
        }
    }
    (known, basic)
}

/// A start year of a range: `2019 – present`, `Jan 2015 - Mar 2019`,
/// `03/2015 – 05/2019`, `2017 m. – dabar`.
static RANGE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?:^|[^\d])(?:\d{1,2}[./])?((?:19[7-9]|20\d)\d)(?:[./]\d{1,2})?(?:\s*m\.)?\s*(?:-|–|—|to|iki|until)\s*(?:[a-z]+\.?\s+)?(?:\d{1,2}[./])?(?:(?:19[7-9]|20\d)\d|present|now|current|today|dabar|siol|настоящ)",
    )
    .ok()
});

/// A start year after "nuo"/"since": `nuo 2015`, `since March 2015`.
static SINCE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\b(?:nuo|since)\s+(?:[a-z]+\s+)?((?:19[7-9]|20\d)\d)").ok());

/// Whether a line is a section heading starting with one of `stems`.
fn heading(line: &str, stems: &[&str]) -> bool {
    let n = norm(line.trim().trim_start_matches('#').trim().trim_end_matches(':'));
    n.split_whitespace().count() <= 4 && stems.iter().any(|s| n.starts_with(s))
}

/// Years of experience (spec §7.2): current year − earliest start year of a
/// range (1970 … now), education sections left out (D40).
pub fn years(text: &str, year: i32) -> Option<u32> {
    let (Some(range), Some(since)) = (RANGE.as_ref(), SINCE.as_ref()) else {
        return None;
    };
    let mut in_education = false;
    let mut earliest: Option<i32> = None;
    for line in text.lines() {
        if heading(line, EDUCATION_HEADINGS) {
            in_education = true;
            continue;
        }
        if heading(line, OTHER_HEADINGS) {
            in_education = false;
            continue;
        }
        if in_education {
            continue;
        }
        let n = norm(line);
        let starts = range
            .captures_iter(&n)
            .chain(since.captures_iter(&n))
            .filter_map(|c| c.get(1).and_then(|m| m.as_str().parse::<i32>().ok()))
            .filter(|y| (MIN_YEAR..=year).contains(y));
        for y in starts {
            earliest = Some(earliest.map_or(y, |e: i32| e.min(y)));
        }
    }
    earliest.and_then(|e| u32::try_from(year - e).ok())
}

/// The city (spec §7.2): first one in the first 15 lines, else the most
/// frequent.
pub fn city(text: &str) -> Option<String> {
    for line in text.lines().take(CITY_HEAD_LINES) {
        if let Some((name, _)) = CITIES
            .iter()
            .find(|(_, stems)| stems.iter().any(|s| has_term_cv(s, line)))
        {
            return Some((*name).to_string());
        }
    }
    let n = norm(text);
    CITIES
        .iter()
        .map(|(name, stems)| (name, stems.iter().map(|s| find_term_cv(s, &n).len()).sum::<usize>()))
        .filter(|(_, c)| *c > 0)
        .max_by_key(|(_, c)| *c)
        .map(|(name, _)| (*name).to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// The sample CV (§15).
    const SAMPLE: &str = include_str!("../../../fixtures/cv/sample.txt");
    /// The all-Lithuanian sample CV.
    const SAMPLE_LT: &str = include_str!("../../../fixtures/cv/sample_lt.txt");

    #[test]
    fn sample_cv_spec_15() {
        let p = parse_cv(SAMPLE, 2026);
        assert_eq!(p.titles.first().map(String::as_str), Some("IT Project Manager"));
        assert!(p.titles.contains(&"Service Desk Team Lead".to_string()));
        assert!(p.titles.contains(&"IT Support Specialist".to_string()));
        assert_eq!(p.queries.first().map(String::as_str), Some("project manager"));
        assert!(p.senior);
        assert_eq!(p.basic_languages, ["german"]);
        assert_eq!(p.languages, ["english", "lithuanian", "russian", "norwegian", "german"]);
        assert_eq!(p.city.as_deref(), Some("Vilnius"));
        assert_eq!(p.years, Some(14), "2012 start; education 2008 – 2012 not counted");
        assert!(p.queries.contains(&"norwegian".to_string()), "{:?}", p.queries);
        assert!(p.queries.len() <= MAX_QUERIES);
        assert!(
            p.queries
                .iter()
                .all(|q| !q.contains("junior") && !q.contains("coordinator")),
            "{:?}",
            p.queries
        );
        let groups: Vec<&str> = p.skills.iter().map(|h| h.group.as_str()).collect();
        assert!(groups.contains(&"Project management") && groups.contains(&"ITSM/Support"));
        assert!(p.query_twins.is_empty());
    }

    #[test]
    fn lithuanian_cv() {
        let p = parse_cv(SAMPLE_LT, 2026);
        assert_eq!(p.titles, ["IT projektų vadovė", "Klientų aptarnavimo vadybininkė"]);
        assert!(p.senior);
        assert_eq!(p.queries.first().map(String::as_str), Some("projektų vadovė"));
        assert_eq!(
            p.query_twins,
            [("projektų vadovė".to_string(), "project manager".to_string())]
        );
        assert_eq!(p.city.as_deref(), Some("Kaunas"));
        assert_eq!(p.years, Some(13), "2013 start; education 2009 – 2013 not counted");
        assert_eq!(p.languages, ["english", "lithuanian", "russian", "swedish"]);
        assert_eq!(p.basic_languages, ["russian"]);
        assert!(p.queries.contains(&"swedish".to_string()));
        assert!(p.skills.iter().any(|h| h.group == "People management"));
    }

    #[test]
    fn title_rules() {
        let t = titles(
            "Worked as Senior Project Manager at X\nHead of IT Operations — Bank\nCOO, Example\nBuhalterė — UAB X\n\
            Komandos vadovavimas, vadovaujanti darbams\nmanager of things\nChief Information Security Officer",
        );
        assert_eq!(
            t,
            [
                "Senior Project Manager",
                "Head of IT Operations",
                "COO",
                "Buhalterė",
                "Chief Information Security Officer"
            ]
        );
        let long = format!("{} Project Manager", "x".repeat(170));
        assert!(titles(&long).is_empty());
        let many: String = (b'a'..b'u').map(|c| format!("Area{} Manager\n", c as char)).collect();
        assert_eq!(titles(&many).len(), MAX_TITLES);
    }

    #[test]
    fn reductions_and_twins() {
        assert_eq!(reduce_title("User Support Team Manager"), "support manager");
        assert_eq!(reduce_title("Service Desk Team Lead"), "service desk lead");
        assert_eq!(reduce_title("Global Supply Chain Manager"), "supply chain manager");
        assert_eq!(reduce_title("Senior IT Project Manager"), "project manager");
        assert_eq!(reduce_title("Chief Operating Officer"), "operations manager");
        assert_eq!(reduce_title("CTO"), "head of it");
        assert_eq!(reduce_title("Head of IT Operations"), "head of it operations");
        assert_eq!(reduce_title("Vyresnysis projektų vadovas"), "projektų vadovas");
        assert_eq!(english_twin("projektų vadovas").as_deref(), Some("project manager"));
        assert_eq!(english_twin("pardavimų vadybininkas").as_deref(), Some("sales manager"));
        assert_eq!(
            english_twin("klientų aptarnavimo vadybininkė").as_deref(),
            Some("customer service manager")
        );
        assert_eq!(english_twin("duomenų analitikas").as_deref(), Some("data analyst"));
        assert_eq!(english_twin("project manager"), None);
        assert!(is_lead("CTO") && is_lead("IT projektų vadovė") && !is_lead("IT Support Specialist"));
    }

    #[test]
    fn years_and_levels() {
        assert_eq!(years("Jan 2015 - Mar 2019\n03/2019 – 05/2021", 2026), Some(11));
        assert_eq!(years("Nuo 2018 m.\n", 2026), Some(8));
        assert_eq!(years("Born 1985. Phone 2015 2016", 2026), None);
        assert_eq!(years("1960 – 1970 and 2030 – present", 2026), None);
        assert_eq!(
            years("Education\nUni 2000 – 2004\nExperience\nPM 2010 – now", 2026),
            Some(16)
        );
        let (known, basic) = languages("English: fluent, German (A1), Russian – good; Polish – elementary");
        assert_eq!(known, ["english", "russian", "german", "polish"]);
        assert_eq!(basic, ["german", "polish"]);
        let (known, _) = languages("Riga, Latvia; Prancūzija");
        assert!(known.is_empty());
    }

    #[test]
    fn non_senior_queries_and_city_fallback() {
        let cv = "Ona\nIT Support Specialist\n2023 – present\nSkills: ITIL, Jira, ServiceNow, incident, Excel\n\n\n\n\n\n\n\n\n\n\n\n\nKlaipėdoje ir Klaipėdos rajone, Kaune";
        let p = parse_cv(cv, 2026);
        assert!(!p.senior);
        // Title and the ITSM group both give "it support specialist" (kept once).
        assert_eq!(p.queries.first().map(String::as_str), Some("it support specialist"));
        assert_eq!(p.queries.iter().filter(|q| *q == "it support specialist").count(), 1);
        assert_eq!(p.city.as_deref(), Some("Klaipėda"));
    }
}
