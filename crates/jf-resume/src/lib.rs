//! 简历文本抽取与敏感信息脱敏（PRD PF-1、PF-5）。
//!
//! M0 阶段提供纯文本规范化；M1 接入 PDF / DOCX 抽取与正则脱敏器。

/// 规范化换行符并去除多余空行。
pub fn normalize_plain_text(raw: &str) -> String {
    raw.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_crlf_and_trims() {
        assert_eq!(
            normalize_plain_text("  hello\r\nworld \r\n "),
            "hello\nworld"
        );
    }
}
