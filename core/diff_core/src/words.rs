use crate::sequences::{Event, Sequences};
use indexmap::{IndexMap, IndexSet};
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

const DICTIONARY: &str = include_str!("../assets/ste-dictionary.tsv");
const CUSTOM_WORDS: &str = include_str!("../assets/custom-words.tsv");
const LONGEST_PHRASE_WORDS: usize = 20;
const SENTENCE_ENDS: [char; 4] = ['.', ':', '!', '?'];

static LISTED_CAPITALS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Z][A-Z'-]+").unwrap());
static FORM_SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",\s*").unwrap());
static LINKS_NAMES_AND_NUMBERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"https?://\S+|\S+\.\S+|\b\d[\d,.]*\b").unwrap());
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z][A-Za-z'-]*").unwrap());
static CODE_SPAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`[^`]*`").unwrap());
static NOT_SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\S+").unwrap());
static APPROVED: LazyLock<Lexicon> = LazyLock::new(Lexicon::approved);

pub struct Lexicon {
    single: IndexSet<String>,
    multi: IndexSet<String>,
    multi_patterns: Vec<Regex>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Flagged {
    pub owner: String,
    pub field: String,
    pub text: String,
    pub words: Vec<String>,
    pub over_20: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WordCheck {
    pub total: usize,
    pub flagged: Vec<Flagged>,
    pub words: IndexMap<String, usize>,
}

fn is_python_upper(text: &str) -> bool {
    text.chars().any(char::is_uppercase) && !text.chars().any(char::is_lowercase)
}

fn rows(table: &str) -> Vec<IndexMap<&str, &str>> {
    let mut lines = table.lines().filter(|line| !line.is_empty());
    let Some(header) = lines.next() else {
        return Vec::new();
    };
    let names: Vec<&str> = header.split('\t').collect();
    lines
        .map(|line| names.iter().copied().zip(line.split('\t')).collect())
        .collect()
}

fn add_forms(table: &str, single: &mut IndexSet<String>, multi: &mut IndexSet<String>) {
    for row in rows(table) {
        if row.get("approved").copied() != Some("yes") {
            continue;
        }
        let word = row.get("word").copied().unwrap_or_default();
        let raw = row.get("forms").copied().unwrap_or_default();
        let listed: Vec<&str> = if is_python_upper(word) {
            LISTED_CAPITALS
                .find_iter(raw)
                .map(|found| found.as_str())
                .collect()
        } else {
            FORM_SEPARATOR.split(raw).collect()
        };
        let forms = std::iter::once(word).chain(listed.into_iter().filter(|form| !form.is_empty()));
        for form in forms {
            let form = form
                .trim_matches(|c: char| matches!(c, ' ' | '.' | '(' | ')'))
                .to_lowercase();
            if form.is_empty() {
                continue;
            }
            if form.contains(' ') {
                multi.insert(form);
            } else {
                single.insert(form);
            }
        }
    }
}

impl Lexicon {
    pub fn from_tables(tables: &[&str]) -> Lexicon {
        let mut single = IndexSet::new();
        let mut multi = IndexSet::new();
        for table in tables {
            add_forms(table, &mut single, &mut multi);
        }
        let mut longest_first: Vec<&String> = multi.iter().collect();
        longest_first.sort_by(|a, b| {
            b.chars()
                .count()
                .cmp(&a.chars().count())
                .then_with(|| a.cmp(b))
        });
        let multi_patterns = longest_first
            .into_iter()
            .map(|phrase| Regex::new(&format!(r"(?i)\b{}\b", regex::escape(phrase))).unwrap())
            .collect();
        Lexicon {
            single,
            multi,
            multi_patterns,
        }
    }

    pub fn approved() -> Lexicon {
        Lexicon::from_tables(&[DICTIONARY, CUSTOM_WORDS])
    }

    pub fn approved_words(&self) -> String {
        let mut all: Vec<&str> = self
            .single
            .iter()
            .chain(self.multi.iter())
            .map(String::as_str)
            .collect();
        all.sort_unstable();
        all.dedup();
        all.join(", ")
    }

    fn plural_ok(&self, word: &str) -> bool {
        let stem = |suffix: &str| word.strip_suffix(suffix);
        stem("s").is_some_and(|w| self.single.contains(w))
            || stem("es").is_some_and(|w| self.single.contains(w))
            || stem("ies").is_some_and(|w| self.single.contains(&format!("{w}y")))
    }

    pub fn misses(&self, text: &str) -> Vec<String> {
        let mut rest = text.to_string();
        for pattern in &self.multi_patterns {
            rest = pattern.replace_all(&rest, " ").into_owned();
        }
        let rest = LINKS_NAMES_AND_NUMBERS.replace_all(&rest, " ");
        let mut out = Vec::new();
        for sentence in sentences(&rest) {
            for (index, found) in WORD.find_iter(sentence).enumerate() {
                let token = found.as_str();
                if index > 0 && token.chars().next().is_some_and(char::is_uppercase) {
                    continue;
                }
                if has_inner_capital(token) || token.contains('_') {
                    continue;
                }
                let word = token.to_lowercase();
                if self.single.contains(&word) || self.plural_ok(&word) {
                    continue;
                }
                out.push(token.to_string());
            }
        }
        out
    }
}

fn has_inner_capital(token: &str) -> bool {
    token
        .chars()
        .zip(token.chars().skip(1))
        .any(|(a, b)| a.is_ascii_lowercase() && b.is_ascii_uppercase())
}

fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut previous: Option<char> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c.is_whitespace() && previous.is_some_and(|p| SENTENCE_ENDS.contains(&p)) {
            let mut end = at + c.len_utf8();
            while let Some(&(next_at, next)) = chars.peek() {
                if !next.is_whitespace() {
                    break;
                }
                end = next_at + next.len_utf8();
                chars.next();
            }
            out.push(&text[start..at]);
            start = end;
            previous = None;
            continue;
        }
        previous = Some(c);
    }
    out.push(&text[start..]);
    out
}

fn event_fields(event: &Event) -> (&'static str, Vec<(&'static str, &str)>) {
    match event {
        Event::Found { label, .. } => ("found", vec![("label", label)]),
        Event::Call { label, .. } => ("call", vec![("label", label)]),
        Event::Return { label, .. } => ("return", vec![("label", label)]),
        Event::SelfCall { label, .. } => ("self", vec![("label", label)]),
        Event::Note { text, .. } => ("note", vec![("text", text)]),
        Event::Frame { guard, .. } => ("frame", vec![("guard", guard)]),
        Event::Else { guard } => ("else", vec![("guard", guard)]),
        Event::End => ("end", Vec::new()),
    }
}

pub fn phrases(facts: &Sequences) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    let mut add = |owner: &str, field: &str, text: &str| {
        out.push((owner.to_string(), field.to_string(), text.to_string()));
    };
    for sequence in &facts.sequences {
        let id = sequence.id.as_str();
        add(id, "trigger", &sequence.trigger);
        add(id, "end", &sequence.end);
        if !sequence.starts.is_empty() {
            add(id, "starts", &sequence.starts);
        }
        for does in &sequence.does {
            add(id, "does", does);
        }
        for lifeline in &sequence.lifelines {
            if !lifeline.subtitle.is_empty() {
                add(id, "subtitle", &lifeline.subtitle);
            }
        }
        for event in &sequence.events {
            let (kind, fields) = event_fields(event);
            for (field, text) in fields {
                if !text.is_empty() {
                    add(id, &format!("{kind} {field}"), text);
                }
            }
        }
    }
    for contract in &facts.contracts {
        let name = contract.name.as_str();
        if !contract.holds.is_empty() {
            add(name, "holds", &contract.holds);
        }
        for intro in &contract.intro {
            add(name, "intro", intro);
        }
        for lane in &contract.lanes {
            add(name, "lane", &lane.title);
            for row in &lane.rows {
                for cell in row {
                    add(name, "action", &cell.action);
                }
            }
        }
    }
    for row in &facts.overview.rows {
        add(&row.sequence, "row label", &row.label);
        for found in &row.boxes {
            if !found.subtitle.is_empty() {
                add(&row.sequence, "box subtitle", &found.subtitle);
            }
        }
        for edge in &row.edges {
            add(&row.sequence, "arrow label", &edge.label);
        }
    }
    for value in &facts.shared_values {
        add(&value.name, "phrase", &value.phrase);
    }
    for value in &facts.held_values {
        add(&value.name, "until", &value.until);
    }
    if let Some(primary) = &facts.primary_line {
        add("primary", "does", &primary.does);
    }
    out
}

pub fn check_with(lexicon: &Lexicon, facts: &Sequences) -> WordCheck {
    let mut check = WordCheck::default();
    for (owner, field, text) in phrases(facts) {
        check.total += 1;
        let prose = CODE_SPAN.replace_all(&text, " ");
        let missed = lexicon.misses(&prose);
        let long = NOT_SPACE.find_iter(&prose).count() > LONGEST_PHRASE_WORDS;
        if missed.is_empty() && !long {
            continue;
        }
        for word in &missed {
            *check.words.entry(word.to_lowercase()).or_insert(0) += 1;
        }
        check.flagged.push(Flagged {
            owner,
            field,
            text,
            words: missed,
            over_20: long,
        });
    }
    check
}

pub fn check(facts: &Sequences) -> WordCheck {
    check_with(&APPROVED, facts)
}

pub fn approved_words() -> String {
    APPROVED.approved_words()
}

impl WordCheck {
    pub fn log_line(&self) -> String {
        let mut counted: Vec<(&String, &usize)> = self.words.iter().collect();
        counted.sort_by(|a, b| b.1.cmp(a.1));
        let words: Vec<String> = counted
            .into_iter()
            .map(|(word, count)| format!("{word} ({count})"))
            .collect();
        format!(
            "words: {} phrases, {} flagged{}",
            self.total,
            self.flagged.len(),
            if words.is_empty() {
                String::new()
            } else {
                format!(": {}", words.join(", "))
            }
        )
    }
}
