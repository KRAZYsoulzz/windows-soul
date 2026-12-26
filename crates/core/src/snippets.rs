//! Quick text snippets with dynamic template placeholders (`{{date}}`, `{{time}}`, `{{iso}}`, `{{clip}}`).
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    /// Short trigger starting with `;`, e.g. `;date` or `;email`.
    pub trigger: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnippetBook {
    pub items: Vec<Snippet>,
}

impl Default for SnippetBook {
    fn default() -> Self {
        Self {
            items: vec![
                Snippet { trigger: ";date".into(), title: "Today's date".into(), body: "{{date}}".into() },
                Snippet { trigger: ";iso".into(), title: "ISO timestamp".into(), body: "{{iso}}".into() },
                Snippet { trigger: ";time".into(), title: "Current time".into(), body: "{{time}}".into() },
                Snippet { trigger: ";shrug".into(), title: "Shrug".into(), body: r"¯\_(ツ)_/¯".into() },
                Snippet { trigger: ";check".into(), title: "Checkmark".into(), body: "✓ ".into() },
            ],
        }
    }
}

impl SnippetBook {
    pub fn load(path: &Path) -> Self {
        let Some(text) = crate::store::read(path) else { return Self::default() };
        toml::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }

    pub fn add(&mut self, trigger: &str, title: &str, body: &str) -> bool {
        let trig = normalize_trigger(trigger);
        let body = body.trim().to_string();
        if trig.len() < 2 || body.is_empty() {
            return false;
        }
        let title = if title.trim().is_empty() { trig.trim_start_matches(';').to_string() } else { title.trim().to_string() };
        if let Some(existing) = self.items.iter_mut().find(|s| s.trigger.eq_ignore_ascii_case(&trig)) {
            existing.title = title;
            existing.body = body;
        } else {
            self.items.push(Snippet { trigger: trig, title, body });
        }
        true
    }

    pub fn remove(&mut self, trigger: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|s| !s.trigger.eq_ignore_ascii_case(trigger));
        self.items.len() != before
    }

    /// Find matching snippets for a search query (supports `;trigger` prefix or general keyword).
    pub fn find(&self, query: &str) -> Vec<&Snippet> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() || q == ";" {
            return self.items.iter().collect();
        }
        let mut hits: Vec<(u8, &Snippet)> = self
            .items
            .iter()
            .filter_map(|s| {
                let tl = s.trigger.to_ascii_lowercase();
                let nl = s.title.to_ascii_lowercase();
                if tl == q {
                    Some((0, s))
                } else if tl.starts_with(&q) {
                    Some((1, s))
                } else if q.starts_with(';') && tl.contains(q.trim_start_matches(';')) {
                    Some((2, s))
                } else if nl.contains(&q) || s.body.to_ascii_lowercase().contains(&q) {
                    Some((3, s))
                } else {
                    None
                }
            })
            .collect();
        hits.sort_by_key(|(rank, _)| *rank);
        hits.into_iter().map(|(_, s)| s).collect()
    }
}

pub fn normalize_trigger(raw: &str) -> String {
    let cleaned: String = raw.trim().chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        String::new()
    } else if cleaned.starts_with(';') {
        cleaned.to_ascii_lowercase()
    } else {
        format!(";{}", cleaned.to_ascii_lowercase())
    }
}

/// Expand snippet dynamic tokens (`{{date}}`, `{{time}}`, `{{iso}}`, `{{clip}}`).
pub fn expand(body: &str, date: &str, time: &str, iso: &str, clip: &str) -> String {
    body.replace("{{date}}", date).replace("{{time}}", time).replace("{{iso}}", iso).replace("{{clip}}", clip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_all_placeholders() {
        let out = expand("Logged {{date}} at {{time}} ({{iso}}): {{clip}}", "2026-12-26", "10:45", "2026-12-26T10:45", "hello");
        assert_eq!(out, "Logged 2026-12-26 at 10:45 (2026-12-26T10:45): hello");
    }

    #[test]
    fn normalizes_and_searches_triggers() {
        let mut book = SnippetBook::default();
        assert!(book.add("addr", "Home Address", "123 Hilltop Ln"));
        let hits = book.find(";addr");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].trigger, ";addr");
        assert_eq!(hits[0].body, "123 Hilltop Ln");
        assert!(book.remove(";addr"));
        assert!(book.find(";addr").is_empty());
    }
}
