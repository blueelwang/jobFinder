//! 招聘平台通用字段解析纯函数（薪资、工作年限、学历等）。

use std::time::{SystemTime, UNIX_EPOCH};

use jf_core::domain::{Education, SalaryRange};

/// 解析中文薪资文本为标准月薪区间（单位：元）。
///
/// 支持常见格式：
/// - `"25-40K·14薪"` / `"25-40k·15薪"`
/// - `"15-25K"` / `"15.5-25.5K"`
/// - `"2万-3.5万"` / `"2-3.5万"` / `"2-3.5W"`
/// - `"8千-1.2万"`
/// - `"12000-18000元/月"` / `"12,000-18,000元/月"`
/// - `"20K以上"` / `"36-48万/年"`
/// - `"面议"` / 日薪 / 时薪返回 `None`
pub fn parse_salary(raw: &str) -> Option<SalaryRange> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("面议") {
        return None;
    }

    // 排除日薪 / 时薪（实习或兼职），避免误算为月薪
    if trimmed.contains("/天")
        || trimmed.contains("/日")
        || trimmed.contains("/时")
        || trimmed.contains("/小时")
        || trimmed.contains("日结")
        || trimmed.contains("时薪")
        || trimmed.contains("按天")
    {
        return None;
    }

    let is_annual = trimmed.contains("/年") || trimmed.contains("年薪") || trimmed.contains("每年");

    let (body, months) = extract_months(trimmed);
    let cleaned = strip_thousands_commas(&body);
    let tokens = extract_salary_tokens(&cleaned);

    let (mut min_f, mut max_f) = match tokens.as_slice() {
        [] => return None,
        [(v, u)] => {
            let mult = u.unwrap_or(1.0);
            let amount = *v * mult;
            (amount, amount)
        }
        [(v1, u1), (v2, u2), ..] => {
            let m1 = u1.or(*u2).unwrap_or(1.0);
            let m2 = u2.or(*u1).unwrap_or(1.0);
            (*v1 * m1, *v2 * m2)
        }
    };

    if is_annual {
        min_f /= 12.0;
        max_f /= 12.0;
    }

    if !min_f.is_finite() || !max_f.is_finite() || min_f <= 0.0 || max_f <= 0.0 {
        return None;
    }

    let a = min_f.round() as u32;
    let b = max_f.round() as u32;
    let (min, max) = if a <= b { (a, b) } else { (b, a) };

    Some(SalaryRange {
        min,
        max,
        months: if months == 0 { 12 } else { months },
    })
}

/// 抽取尾部 `"·14薪"` / `"15薪"` 等年薪月数标记，并返回剥离后的主体字符串。
fn extract_months(input: &str) -> (String, u8) {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    for (idx, &(byte_pos, ch)) in chars.iter().enumerate() {
        if ch == '薪' && idx > 0 && chars[idx - 1].1.is_ascii_digit() {
            let mut start = idx - 1;
            while start > 0 && chars[start - 1].1.is_ascii_digit() {
                start -= 1;
            }
            let num_start = chars[start].0;
            let digits = &input[num_start..byte_pos];
            if let Ok(m) = digits.parse::<u8>()
                && (1..=36).contains(&m)
            {
                // 连同数字前的常见分隔符一并剥离
                let mut cut_start = start;
                while cut_start > 0 {
                    let prev = chars[cut_start - 1].1;
                    if prev.is_whitespace()
                        || matches!(prev, '·' | '•' | '・' | '*' | '×' | '/' | ',' | '，')
                    {
                        cut_start -= 1;
                    } else {
                        break;
                    }
                }
                let cut_byte = chars[cut_start].0;
                let end_byte = byte_pos + ch.len_utf8();
                let mut rest = String::with_capacity(input.len());
                rest.push_str(&input[..cut_byte]);
                rest.push_str(&input[end_byte..]);
                return (rest, m);
            }
        }
    }
    (input.to_string(), 12)
}

/// 去掉数字内部的千分位逗号（例如 `"12,000"` -> `"12000"`）。
fn strip_thousands_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == ','
            && i > 0
            && i + 1 < chars.len()
            && chars[i - 1].is_ascii_digit()
            && chars[i + 1].is_ascii_digit()
        {
            continue;
        }
        out.push(c);
    }
    out
}

/// 从文本中按顺序提取 `(数值, 可选单位倍率)`。
fn extract_salary_tokens(input: &str) -> Vec<(f64, Option<f64>)> {
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut tokens = Vec::new();

    while i < len {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }

        let start = i;
        let mut seen_dot = false;
        while i < len {
            if chars[i].is_ascii_digit() {
                i += 1;
            } else if chars[i] == '.' && !seen_dot && i + 1 < len && chars[i + 1].is_ascii_digit() {
                seen_dot = true;
                i += 1;
            } else {
                break;
            }
        }

        let num_str: String = chars[start..i].iter().collect();
        let Ok(value) = num_str.parse::<f64>() else {
            continue;
        };

        // 跳过数字与单位之间可能存在的空格
        let mut j = i;
        while j < len && chars[j].is_whitespace() {
            j += 1;
        }

        let unit = if j < len {
            match chars[j] {
                'k' | 'K' | '千' => {
                    i = j + 1;
                    Some(1_000.0)
                }
                'w' | 'W' | '万' => {
                    i = j + 1;
                    Some(10_000.0)
                }
                '元' => {
                    i = j + 1;
                    Some(1.0)
                }
                _ => None,
            }
        } else {
            None
        };

        tokens.push((value, unit));
    }

    tokens
}

/// 解析中文工作年限要求为最低工作年限（年）；`None` 表示不限或应届/在校。
///
/// 示例：
/// - `"3-5年"` -> `Some(3)`
/// - `"5年以上"` -> `Some(5)`
/// - `"1年以内"` -> `Some(0)`
/// - `"经验不限"` / `"在校/应届"` -> `None`
pub fn parse_min_years(raw: &str) -> Option<u8> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.contains("不限")
        || trimmed.contains("应届")
        || trimmed.contains("在校")
        || trimmed.contains("无经验")
        || trimmed.contains("实习")
    {
        return None;
    }

    if trimmed.contains("以内") || trimmed.contains("以下") || trimmed.contains("不满") {
        return Some(0);
    }

    // 提取第一个连续 ASCII 数字
    let mut digits = String::new();
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    if !digits.is_empty() {
        return digits.parse::<u8>().ok();
    }

    // 兼容少量中文数字写法（如 "三年以上"）
    for ch in trimmed.chars() {
        let mapped = match ch {
            '一' => Some(1),
            '二' | '两' => Some(2),
            '三' => Some(3),
            '四' => Some(4),
            '五' => Some(5),
            '六' => Some(6),
            '七' => Some(7),
            '八' => Some(8),
            '九' => Some(9),
            '十' => Some(10),
            _ => None,
        };
        if mapped.is_some() {
            return mapped;
        }
    }

    None
}

/// 解析中文学历要求为 `Education` 枚举。
///
/// 支持 `"大专"` / `"本科"` / `"硕士"` / `"博士"` / `"学历不限"` 等常见写法；
/// 若包含多个学历（如 `"本科/硕士"`），取最低准入门槛。
pub fn parse_education(raw: &str) -> Education {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("不限") {
        return Education::Any;
    }

    let lower = trimmed.to_lowercase();
    if lower.contains("大专") || lower.contains("专科") {
        Education::College
    } else if lower.contains("本科") || lower.contains("学士") || lower.contains("bachelor") {
        Education::Bachelor
    } else if lower.contains("硕士")
        || lower.contains("研究生")
        || lower.contains("mba")
        || lower.contains("master")
    {
        Education::Master
    } else if lower.contains("博士") || lower.contains("phd") || lower.contains("doctor") {
        Education::Doctor
    } else {
        Education::Any
    }
}

/// URL query 参数百分号编码（RFC 3986 unreserved 保留）。
pub(crate) fn encode_url_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(*b));
            }
            other => {
                out.push('%');
                out.push(hex_digit(other >> 4));
                out.push(hex_digit(other & 0x0F));
            }
        }
    }
    out
}

fn hex_digit(v: u8) -> char {
    match v {
        0..=9 => char::from(b'0' + v),
        10..=15 => char::from(b'A' + (v - 10)),
        _ => '0',
    }
}

pub(crate) fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_various_salary_formats() {
        assert_eq!(
            parse_salary("25-40K·14薪"),
            Some(SalaryRange {
                min: 25_000,
                max: 40_000,
                months: 14,
            })
        );
        assert_eq!(
            parse_salary("15-25K"),
            Some(SalaryRange {
                min: 15_000,
                max: 25_000,
                months: 12,
            })
        );
        assert_eq!(
            parse_salary("2万-3.5万"),
            Some(SalaryRange {
                min: 20_000,
                max: 35_000,
                months: 12,
            })
        );
        assert_eq!(
            parse_salary("2-3.5万·15薪"),
            Some(SalaryRange {
                min: 20_000,
                max: 35_000,
                months: 15,
            })
        );
        assert_eq!(
            parse_salary("12000-18000元/月"),
            Some(SalaryRange {
                min: 12_000,
                max: 18_000,
                months: 12,
            })
        );
        assert_eq!(
            parse_salary("12,000-18,000元/月"),
            Some(SalaryRange {
                min: 12_000,
                max: 18_000,
                months: 12,
            })
        );
        assert_eq!(
            parse_salary("8千-1.2万"),
            Some(SalaryRange {
                min: 8_000,
                max: 12_000,
                months: 12,
            })
        );
        assert_eq!(
            parse_salary("20K以上"),
            Some(SalaryRange {
                min: 20_000,
                max: 20_000,
                months: 12,
            })
        );
        assert_eq!(
            parse_salary("36-48万/年"),
            Some(SalaryRange {
                min: 30_000,
                max: 40_000,
                months: 12,
            })
        );
        assert_eq!(parse_salary("面议"), None);
        assert_eq!(parse_salary("200-300元/天"), None);
        assert_eq!(parse_salary("60元/小时"), None);
        assert_eq!(parse_salary(""), None);
    }

    #[test]
    fn parses_min_years_formats() {
        assert_eq!(parse_min_years("3-5年"), Some(3));
        assert_eq!(parse_min_years("5年以上"), Some(5));
        assert_eq!(parse_min_years("10年以上"), Some(10));
        assert_eq!(parse_min_years("1年以内"), Some(0));
        assert_eq!(parse_min_years("1年以下"), Some(0));
        assert_eq!(parse_min_years("经验不限"), None);
        assert_eq!(parse_min_years("在校/应届"), None);
        assert_eq!(parse_min_years("应届生"), None);
        assert_eq!(parse_min_years("三年以上"), Some(3));
        assert_eq!(parse_min_years(""), None);
    }

    #[test]
    fn parses_education_formats() {
        assert_eq!(parse_education("大专"), Education::College);
        assert_eq!(parse_education("专科及以上"), Education::College);
        assert_eq!(parse_education("本科"), Education::Bachelor);
        assert_eq!(parse_education("统招本科及以上"), Education::Bachelor);
        assert_eq!(parse_education("本科/硕士"), Education::Bachelor);
        assert_eq!(parse_education("硕士"), Education::Master);
        assert_eq!(parse_education("硕士及以上"), Education::Master);
        assert_eq!(parse_education("博士"), Education::Doctor);
        assert_eq!(parse_education("学历不限"), Education::Any);
        assert_eq!(parse_education("高中"), Education::Any);
        assert_eq!(parse_education(""), Education::Any);
    }
}
