use crate::domain::ports::Highlighter;
use crate::domain::review::{LineTokens, Token};
use tree_sitter::Language;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter as Parser};

const KOTLIN_HIGHLIGHTS: &str = include_str!("kotlin.scm");

const CAPTURES: [(&str, Option<&str>); 27] = [
    ("attribute", Some("attribute")),
    ("boolean", Some("constant")),
    ("comment", Some("comment")),
    ("constant", Some("constant")),
    ("constructor", Some("type")),
    ("embedded", None),
    ("escape", Some("string")),
    ("function", Some("function")),
    ("keyword", Some("keyword")),
    ("label", Some("property")),
    ("module", Some("type")),
    ("number", Some("constant")),
    ("operator", None),
    ("property", Some("property")),
    ("punctuation", None),
    ("string", Some("string")),
    ("tag", Some("tag")),
    ("type", Some("type")),
    ("variable", None),
    ("variable.builtin", Some("keyword")),
    ("variable.parameter", None),
    ("character", Some("string")),
    ("include", Some("keyword")),
    ("conditional", Some("keyword")),
    ("repeat", Some("keyword")),
    ("exception", Some("keyword")),
    ("method", Some("function")),
];

struct Grammar {
    extensions: &'static [&'static str],
    configuration: HighlightConfiguration,
}

pub struct TreeSitter {
    grammars: Vec<Grammar>,
}

fn grammar(
    extensions: &'static [&'static str],
    language: Language,
    name: &str,
    highlights: &str,
) -> Option<Grammar> {
    let mut configuration = HighlightConfiguration::new(language, name, highlights, "", "")
        .map_err(|error| eprintln!("obelus: no colors for {name}: {error}"))
        .ok()?;
    configuration.configure(&CAPTURES.map(|(capture, _)| capture));
    Some(Grammar {
        extensions,
        configuration,
    })
}

impl TreeSitter {
    pub fn new() -> TreeSitter {
        let javascript = [
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
        ]
        .join("\n");
        let typescript = [
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
        ]
        .join("\n");
        let tsx = [
            javascript.as_str(),
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
        ]
        .join("\n");
        let grammars = [
            grammar(
                &["rs"],
                tree_sitter_rust::LANGUAGE.into(),
                "rust",
                tree_sitter_rust::HIGHLIGHTS_QUERY,
            ),
            grammar(
                &["swift"],
                tree_sitter_swift::LANGUAGE.into(),
                "swift",
                tree_sitter_swift::HIGHLIGHTS_QUERY,
            ),
            grammar(
                &["ts", "mts", "cts"],
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                "typescript",
                &typescript,
            ),
            grammar(
                &["tsx"],
                tree_sitter_typescript::LANGUAGE_TSX.into(),
                "tsx",
                &tsx,
            ),
            grammar(
                &["js", "mjs", "cjs", "jsx"],
                tree_sitter_javascript::LANGUAGE.into(),
                "javascript",
                &javascript,
            ),
            grammar(
                &["kt", "kts"],
                tree_sitter_kotlin_ng::LANGUAGE.into(),
                "kotlin",
                KOTLIN_HIGHLIGHTS,
            ),
            grammar(
                &["py"],
                tree_sitter_python::LANGUAGE.into(),
                "python",
                tree_sitter_python::HIGHLIGHTS_QUERY,
            ),
            grammar(
                &["json"],
                tree_sitter_json::LANGUAGE.into(),
                "json",
                tree_sitter_json::HIGHLIGHTS_QUERY,
            ),
            grammar(
                &["toml"],
                tree_sitter_toml_ng::LANGUAGE.into(),
                "toml",
                tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
            ),
            grammar(
                &["yml", "yaml"],
                tree_sitter_yaml::LANGUAGE.into(),
                "yaml",
                tree_sitter_yaml::HIGHLIGHTS_QUERY,
            ),
            grammar(
                &["css"],
                tree_sitter_css::LANGUAGE.into(),
                "css",
                tree_sitter_css::HIGHLIGHTS_QUERY,
            ),
            grammar(
                &["html", "htm"],
                tree_sitter_html::LANGUAGE.into(),
                "html",
                tree_sitter_html::HIGHLIGHTS_QUERY,
            ),
            grammar(
                &["sh", "bash", "zsh"],
                tree_sitter_bash::LANGUAGE.into(),
                "bash",
                tree_sitter_bash::HIGHLIGHT_QUERY,
            ),
        ];
        TreeSitter {
            grammars: grammars.into_iter().flatten().collect(),
        }
    }

    fn grammar_of(&self, path: &str) -> Option<&Grammar> {
        let extension = path.rsplit_once('.')?.1;
        self.grammars
            .iter()
            .find(|grammar| grammar.extensions.contains(&extension))
    }
}

struct Positions {
    lines: Vec<u32>,
    columns: Vec<u32>,
}

fn positions_of(text: &str) -> Positions {
    let mut lines = vec![0; text.len() + 1];
    let mut columns = vec![0; text.len() + 1];
    let (mut line, mut column) = (0u32, 0u32);
    for (at, character) in text.char_indices() {
        for byte in at..at + character.len_utf8() {
            lines[byte] = line;
            columns[byte] = column;
        }
        if character == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    lines[text.len()] = line;
    columns[text.len()] = column;
    Positions { lines, columns }
}

fn add_token(
    tokens: &mut LineTokens,
    positions: &Positions,
    text: &str,
    start: usize,
    end: usize,
    kind: &str,
) {
    let mut from = start;
    while from < end {
        let line_end = text[from..end]
            .find('\n')
            .map_or(end, |offset| from + offset);
        if line_end > from {
            let line = positions.lines[from] as usize;
            if tokens.len() <= line {
                tokens.resize(line + 1, Vec::new());
            }
            tokens[line].push(Token(
                positions.columns[from],
                positions.columns[line_end],
                kind.to_string(),
            ));
        }
        from = line_end + 1;
    }
}

impl Highlighter for TreeSitter {
    fn tokens(&self, path: &str, text: &str) -> LineTokens {
        let Some(grammar) = self.grammar_of(path) else {
            return Vec::new();
        };
        let mut parser = Parser::new();
        let Ok(events) =
            parser.highlight(&grammar.configuration, text.as_bytes(), None, None, |_| {
                None
            })
        else {
            return Vec::new();
        };
        let positions = positions_of(text);
        let mut tokens = LineTokens::new();
        let mut open: Vec<usize> = Vec::new();
        for event in events {
            match event {
                Ok(HighlightEvent::HighlightStart(highlight)) => open.push(highlight.0),
                Ok(HighlightEvent::HighlightEnd) => {
                    open.pop();
                }
                Ok(HighlightEvent::Source { start, end }) => {
                    if let Some(kind) = open.last().and_then(|&index| CAPTURES[index].1) {
                        add_token(&mut tokens, &positions, text, start, end, kind);
                    }
                }
                Err(_) => return Vec::new(),
            }
        }
        tokens
    }
}
