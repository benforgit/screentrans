//! Conservative local hints. Classification never rewrites the user message.
use unicode_script::{Script, UnicodeScript};
use whatlang::Lang;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Language {
    #[default]
    Unknown,
    NoText,
    Mixed,
    Chinese,
    Japanese,
    English,
    French,
    German,
    Spanish,
    Korean,
    Russian,
}
use Language::*;
pub const SOURCES: &[Language] = &[
    Chinese, Japanese, English, French, German, Spanish, Korean, Russian,
];
pub const TARGETS: &[&str] = &[
    "简体中文",
    "繁体中文",
    "英语",
    "日语",
    "法语",
    "德语",
    "西班牙语",
    "韩语",
    "俄语",
];
impl Language {
    pub fn name(self) -> &'static str {
        match self {
            Unknown => "待判断",
            NoText => "无正文",
            Mixed => "多语言",
            Chinese => "中文",
            Japanese => "日语",
            English => "英语",
            French => "法语",
            German => "德语",
            Spanish => "西班牙语",
            Korean => "韩语",
            Russian => "俄语",
        }
    }
    pub fn hint(self) -> Option<&'static str> {
        SOURCES.contains(&self).then(|| self.name())
    }
    fn merge(self, other: Self) -> Self {
        match (self, other) {
            (NoText, x) | (x, NoText) => x,
            (Unknown, x) | (x, Unknown) => x,
            (a, b) if a == b => a,
            _ => Mixed,
        }
    }
}

// Ignore machine tokens only in the evidence copy, never in the OCR editor.
fn machine(s: &str) -> bool {
    let s = s.trim_matches(|c: char| "()[]{}<>《》“”\",;!?，。；！？".contains(c));
    if s.is_empty() {
        return true;
    }
    let ascii = s.to_ascii_lowercase();
    if ascii.contains("://")
        || ascii.starts_with("www.")
        || s.contains('@')
        || s.contains('_')
        || s.contains("::")
        || ascii.starts_with("ctrl+")
        || ascii.starts_with("alt+")
    {
        return true;
    }
    if s.is_ascii()
        && s.split_once('.').is_some_and(|(host, rest)| {
            !host.is_empty() && rest.chars().take_while(char::is_ascii_alphabetic).count() >= 2
        })
    {
        return true;
    }
    let version = ascii.strip_prefix('v').unwrap_or(&ascii);
    version.chars().next().is_some_and(char::is_numeric)
        && version
            .chars()
            .all(|c| c.is_numeric() || ".．-+:,/%".contains(c))
}

fn western(words: &str) -> Language {
    if words.split_whitespace().count() < 3 {
        return Unknown;
    }
    let Some(info) = whatlang::detect(words) else {
        return Unknown;
    };
    let common = words
        .split_whitespace()
        .filter(|w| {
            matches!(
                w.to_ascii_lowercase().as_str(),
                "the"
                    | "this"
                    | "your"
                    | "you"
                    | "and"
                    | "with"
                    | "from"
                    | "please"
                    | "is"
                    | "to"
                    | "for"
                    | "of"
                    | "in"
                    | "it"
                    | "can"
                    | "will"
                    | "are"
                    | "again"
                    | "not"
                    | "be"
            )
        })
        .count();
    if common >= 2 || (common >= 1 && info.lang() == Lang::Eng) {
        return English;
    }
    if info.confidence() < 0.25 {
        return Unknown;
    }
    match info.lang() {
        Lang::Eng => English,
        Lang::Fra => French,
        Lang::Deu => German,
        Lang::Spa => Spanish,
        _ => Unknown,
    }
}
fn paragraph(text: &str) -> Language {
    let (mut han, mut kana, mut hangul, mut cyrillic) = (0, 0, 0, 0);
    let mut any = false;
    let mut latin = String::new();
    let mut latin_run = 0;
    let mut phrase = false;
    for part in text.split(|c: char| c.is_whitespace() || "。，！？；「」【】（）".contains(c))
    {
        if part.is_empty() {
            continue;
        }
        if machine(part)
            && !matches!(
                part.chars().next().unwrap().script(),
                Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul
            )
        {
            latin_run = 0;
            continue;
        }
        // Count script runs separately even when OCR removed spaces.
        let mut chars = part.char_indices().peekable();
        while let Some((start, c)) = chars.next() {
            let script = c.script();
            if script == Script::Latin
                && start > 0
                && (part[start..].starts_with("https://") || part[start..].starts_with("http://"))
            {
                break;
            }
            if !c.is_alphabetic() {
                continue;
            }
            any = true;
            if script != Script::Latin {
                latin_run = 0;
            }
            match script {
                Script::Han => han += 1,
                Script::Hiragana | Script::Katakana => kana += 1,
                Script::Hangul => hangul += 1,
                Script::Cyrillic => cyrillic += 1,
                Script::Latin => {
                    while chars
                        .next_if(|(_, v)| v.script() == Script::Latin && v.is_alphabetic())
                        .is_some()
                    {}
                    let end = chars.peek().map_or(part.len(), |p| p.0);
                    let token = &part[start..end];
                    if token.len() > 1 && token.chars().all(|c| c.is_ascii_uppercase()) {
                        latin_run = 0;
                        continue;
                    }
                    latin_run += 1;
                    phrase |=
                        latin_run >= 2 && token.len() > 1 && token.starts_with(char::is_lowercase);
                    latin.push_str(token);
                    latin.push(' ');
                }
                _ => {}
            }
        }
    }
    if phrase && (han >= 4 || kana >= 2 || hangul >= 3) {
        return Mixed;
    }
    if !any {
        return NoText;
    }
    let mut lang = if kana >= 2 || (kana == 1 && han >= 2) {
        Japanese
    } else if han >= 6 {
        Chinese
    } else {
        Unknown
    };
    if hangul >= 3 {
        lang = lang.merge(Korean);
    }
    if cyrillic >= 12 && whatlang::detect_lang(text) == Some(Lang::Rus) {
        lang = lang.merge(Russian);
    }
    if lang != Unknown && !phrase {
        return lang;
    }
    lang.merge(western(&latin))
}

pub fn detect(text: &str) -> Language {
    // Bound work on long pasted text. A short ambiguous line may still
    // contribute evidence to the whole paragraph.
    let text = &text[..text.floor_char_boundary(32768.min(text.len()))];
    let mut lang = NoText;
    for line in text.lines().filter(|l| !l.trim().is_empty()).take(128) {
        lang = lang.merge(paragraph(line));
        if lang == Mixed {
            return Mixed;
        }
    }
    if matches!(lang, Unknown | NoText) && text.contains('\n') {
        paragraph(text)
    } else {
        lang
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn examples() {
        for (s, l) in [
            ("東京", Unknown),
            ("请使用 Rust 和 Python 调用 API", Chinese),
            ("https://example.org/中文", NoText),
            ("选择目标目录 Select a folder", Mixed),
            ("請先儲存您的設定。\nDevice not found", Mixed),
            ("OK", Unknown),
            ("Save changes", Unknown),
            ("こんにちは", Japanese),
            ("更新を確認しています。", Japanese),
            ("请检查当前 API 设置。", Chinese),
            ("請先儲存您的設定。", Chinese),
            ("Please select the output folder.", English),
            ("请检查当前设置。 Please check your settings.", Mixed),
            ("Please try again later.\n画面を確認してください。", Mixed),
            (
                "https://example.org/docs?q=1 user@example.org v2.3.4 1234",
                NoText,
            ),
            ("Ctrl+Shift+S", NoText),
            ("foo_bar std::io", NoText),
            ("请先打开以下链接https://example.org", Chinese),
        ] {
            assert_eq!(detect(s), l, "{s}");
        }
    }
}
