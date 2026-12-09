//! 简历敏感信息脱敏（PRD PF-5）。

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

const PHONE_PLACEHOLDER: &str = "[已脱敏手机号]";
const EMAIL_PLACEHOLDER: &str = "[已脱敏邮箱]";
const ID_CARD_PLACEHOLDER: &str = "[已脱敏证件号]";
const NAME_PLACEHOLDER: &str = "[已脱敏姓名]";

/// 18 位中国大陆居民身份证号。
static ID_CARD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[1-9]\d{5}(?:19|20)\d{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])\d{3}[0-9Xx]")
        .expect("valid id card regex")
});

/// 常见电子邮箱。
static EMAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").expect("valid email regex")
});

/// 中国大陆 11 位手机号（兼容中间空格或横杠分隔，如 138-0013-8000 / 138 0013 8000）。
static PHONE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"1[3-9]\d[ -]?\d{4}[ -]?\d{4}").expect("valid phone regex"));

/// 姓名字段前缀（如 `姓名：张三`、`姓名: 张三`）。
static NAME_FIELD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"姓名[ \t]*[:：][ \t]*").expect("valid name field regex"));

/// 各类敏感信息的脱敏计数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactCounts {
    pub phones: usize,
    pub emails: usize,
    pub id_cards: usize,
    pub names: usize,
}

/// 敏感信息脱敏结果报告。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactReport {
    pub redacted_text: String,
    pub counts: RedactCounts,
}

/// 对简历文本执行敏感信息脱敏（手机号、邮箱、18 位身份证号、姓名字段及显式姓名）。
pub fn redact_pii(text: &str, explicit_name: Option<&str>) -> RedactReport {
    let mut counts = RedactCounts::default();

    // 1. 先脱敏 18 位身份证号，避免中间 11 位数字被误判为手机号
    let (step1, id_cards) = replace_with_boundaries(text, &ID_CARD_RE, ID_CARD_PLACEHOLDER, true);
    counts.id_cards = id_cards;

    // 2. 再脱敏邮箱，避免手机号前缀邮箱（如 13800138000@163.com）被局部替换
    let (step2, emails) = replace_all_counted(&step1, &EMAIL_RE, EMAIL_PLACEHOLDER);
    counts.emails = emails;

    // 3. 脱敏中国大陆手机号
    let (step3, phones) = replace_with_boundaries(&step2, &PHONE_RE, PHONE_PLACEHOLDER, false);
    counts.phones = phones;

    // 4. 识别“姓名：XXX / 姓名: XXX”行并替换 XXX
    let (step4, field_names) = redact_name_fields(&step3);
    counts.names += field_names;

    // 5. 若显式传入姓名（去首尾空白后长度 >= 2 字符），替换其余所有出现位置
    let redacted_text = if let Some(name) = explicit_name.map(str::trim)
        && name.chars().count() >= 2
    {
        let (replaced, explicit_hits) = replace_literal_counted(&step4, name, NAME_PLACEHOLDER);
        counts.names += explicit_hits;
        replaced
    } else {
        step4
    };

    RedactReport {
        redacted_text,
        counts,
    }
}

fn replace_all_counted(input: &str, re: &Regex, replacement: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut last = 0usize;
    let mut count = 0usize;

    for m in re.find_iter(input) {
        out.push_str(&input[last..m.start()]);
        out.push_str(replacement);
        last = m.end();
        count += 1;
    }

    if count == 0 {
        return (input.to_string(), 0);
    }
    out.push_str(&input[last..]);
    (out, count)
}

/// 仅当匹配项前后不在数字（或可选 ASCII 字母数字）内部时执行替换。
fn replace_with_boundaries(
    input: &str,
    re: &Regex,
    replacement: &str,
    trailing_alnum_blocks: bool,
) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut last = 0usize;
    let mut count = 0usize;

    for m in re.find_iter(input) {
        let prev_char = input[..m.start()].chars().next_back();
        let next_char = input[m.end()..].chars().next();

        let prev_blocked = prev_char.is_some_and(|c| c.is_ascii_digit());
        let next_blocked = next_char.is_some_and(|c| {
            if trailing_alnum_blocks {
                c.is_ascii_alphanumeric()
            } else {
                c.is_ascii_digit()
            }
        });

        if prev_blocked || next_blocked {
            continue;
        }

        out.push_str(&input[last..m.start()]);
        out.push_str(replacement);
        last = m.end();
        count += 1;
    }

    if count == 0 {
        return (input.to_string(), 0);
    }
    out.push_str(&input[last..]);
    (out, count)
}

fn redact_name_fields(input: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut count = 0usize;

    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let (replaced_line, line_hits) = redact_name_fields_in_line(line);
        out.push_str(&replaced_line);
        count += line_hits;
    }

    (out, count)
}

fn redact_name_fields_in_line(line: &str) -> (String, usize) {
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0usize;
    let mut count = 0usize;

    while let Some(m) = NAME_FIELD_RE.find_at(line, cursor) {
        let val_start = m.end();
        let rest = &line[val_start..];
        let val_len = find_name_value_end(rest);
        let candidate = rest[..val_len].trim_end();

        if candidate.is_empty() || candidate == NAME_PLACEHOLDER {
            out.push_str(&line[cursor..val_start]);
            cursor = val_start;
            continue;
        }

        out.push_str(&line[cursor..val_start]);
        out.push_str(NAME_PLACEHOLDER);
        cursor = val_start + candidate.len();
        count += 1;
    }

    if count == 0 {
        return (line.to_string(), 0);
    }
    out.push_str(&line[cursor..]);
    (out, count)
}

/// 查找 `姓名：` 后姓名值结束的字节偏移，避免吞掉同行的后续字段（如 `| 性别：男`、`  电话：...`）。
fn find_name_value_end(rest: &str) -> usize {
    if rest.starts_with(NAME_PLACEHOLDER) {
        return NAME_PLACEHOLDER.len();
    }

    let bytes = rest.as_bytes();
    for (idx, ch) in rest.char_indices() {
        if matches!(ch, '|' | '｜' | '/' | '／' | ',' | '，' | ';' | '；' | '\t') {
            return idx;
        }
        if ch == ' ' {
            // 连续两个及以上空格视为字段分隔符
            if bytes.get(idx + 1) == Some(&b' ') {
                return idx;
            }
            // 空格后紧跟另一键值字段（如 ` 性别：男`、` 电话:...`）
            let after_space = &rest[idx + 1..];
            if starts_with_key_value_field(after_space) {
                return idx;
            }
        }
    }

    rest.len()
}

fn starts_with_key_value_field(s: &str) -> bool {
    let first_token = s.split(|c: char| c.is_whitespace()).next().unwrap_or("");
    first_token.contains(':') || first_token.contains('：')
}

fn replace_literal_counted(input: &str, needle: &str, replacement: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut last = 0usize;
    let mut count = 0usize;

    for (start, _) in input.match_indices(needle) {
        out.push_str(&input[last..start]);
        out.push_str(replacement);
        last = start + needle.len();
        count += 1;
    }

    if count == 0 {
        return (input.to_string(), 0);
    }
    out.push_str(&input[last..]);
    (out, count)
}
