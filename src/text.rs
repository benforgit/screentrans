//! Keep verbatim OCR alongside a conservative, editable reading order.
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub confidence: f32,
    pub left: u32,
    pub top: u32,
    pub bottom: u32,
}

pub fn needs_review(lines: &[Line]) -> bool {
    let mut score = 0.0;
    let mut total = 0;
    for line in lines {
        let count = line.text.trim().chars().count();
        score += line.confidence * count as f32;
        total += count;
    }
    total > 0 && (!score.is_finite() || score / (total as f32) < 0.75)
}

fn cjk(c: char) -> bool {
    matches!(c as u32,0x3040..=0x30ff|0x3400..=0x9fff|0xf900..=0xfaff|0x20000..=0x323af)
}

fn list(s: &str) -> bool {
    let suffix = s.trim_start_matches(|c: char| c.is_ascii_digit());
    ["•", "●", "- ", "* ", "– "]
        .iter()
        .any(|p| s.starts_with(*p))
        || (suffix.len() < s.len()
            && (suffix.starts_with("、") || suffix.starts_with(". ") || suffix.starts_with(") ")))
}

fn needs_space(a: char, b: char) -> bool {
    !(cjk(a) && cjk(b)
        || "，。！？、；：）】》」』…,.!?;:)]}".contains(b)
        || "，。！？、；：（【《「『([{".contains(a))
}

fn append(out: &mut String, s: &str, soft_wrap: bool) {
    let mut pending = soft_wrap;
    for c in s.chars() {
        if c.is_whitespace() {
            pending = true;
            continue;
        }
        if pending
            && let Some(prev) = out.chars().next_back()
            && prev != '\n'
            && needs_space(prev, c)
            && !(soft_wrap && "-/".contains(prev))
        {
            out.push(' ');
        }
        pending = false;
        out.push(c);
    }
}

// Group fragments split by detection before using vertical gaps to infer paragraphs.
pub fn clean(lines: &[Line]) -> String {
    let mut rows: Vec<Vec<&Line>> = Vec::new();
    for line in lines.iter().filter(|l| !l.text.trim().is_empty()) {
        if let Some(row) = rows.last_mut() {
            let first = row[0];
            let overlap = first
                .bottom
                .min(line.bottom)
                .saturating_sub(first.top.max(line.top));
            if overlap * 2 >= (first.bottom - first.top).min(line.bottom - line.top) {
                row.push(line);
                continue;
            }
        }
        rows.push(vec![line]);
    }
    let mut out = String::new();
    let mut previous: Option<&Line> = None;
    let mut was_list = false;
    for mut row in rows {
        row.sort_by_key(|l| l.left);
        let first = row[0];
        let is_list = list(first.text.trim());
        if let Some(prev) = previous {
            let gap = first.top.saturating_sub(prev.bottom);
            let height = (prev.bottom - prev.top).max(first.bottom - first.top);
            if gap > height {
                out.push_str("\n\n");
            } else if is_list || was_list {
                out.push('\n');
            }
        }
        for fragment in row {
            append(&mut out, fragment.text.trim(), true);
        }
        previous = Some(first);
        was_list = is_list;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rows(s: &[&str]) -> Vec<Line> {
        s.iter()
            .enumerate()
            .map(|(n, s)| Line {
                text: s.to_string(),
                confidence: 1.0,
                left: 0,
                top: n as u32 * 15,
                bottom: n as u32 * 15 + 10,
            })
            .collect()
    }
    #[test]
    fn low_confidence() {
        let mut lines = rows(&["ok", "unreadable text"]);
        lines[1].confidence = 0.5;
        assert!(needs_review(&lines));
        lines[1].confidence = 0.98;
        assert!(!needs_review(&lines));
    }
    #[test]
    fn wraps() {
        assert_eq!(
            clean(&rows(&[" Hello   world  ,", "test 123.45!"])),
            "Hello world, test 123.45!"
        );
        assert_eq!(
            clean(&rows(&["截图 翻译，", "自动整理。"])),
            "截图翻译，自动整理。"
        );
        assert_eq!(clean(&rows(&["文字を", "読みます。"])), "文字を読みます。");
        assert_eq!(
            clean(&rows(&["使用 Rust 和 API", "进行测试。"])),
            "使用 Rust 和 API 进行测试。"
        );
        assert_eq!(
            clean(&rows(&["well-", "known https://example.com/a?b=1"])),
            "well-known https://example.com/a?b=1"
        );
    }
    #[test]
    fn preserve_structure() {
        assert_eq!(
            clean(&rows(&["1. Apple", "2. Pear", "• 香蕉"])),
            "1. Apple\n2. Pear\n• 香蕉"
        );
        let mut lines = rows(&["First", "Next"]);
        lines[1].top += 30;
        lines[1].bottom += 30;
        assert_eq!(clean(&lines), "First\n\nNext");
        lines[0].left = 150;
        lines[1].top = 1;
        lines[1].bottom = 11;
        assert_eq!(clean(&lines), "Next First");
        assert!(clean(&[]).is_empty());
    }
}
