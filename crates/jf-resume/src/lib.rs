//! 简历文本抽取与敏感信息脱敏（PRD PF-1、PF-5）。

mod basic;
mod error;
mod extract;
mod redact;

pub use basic::extract_basic_structured;
pub use error::ResumeError;
pub use extract::{extract_docx_bytes, extract_from_path, normalize_plain_text};
pub use redact::{RedactCounts, RedactReport, redact_pii};

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use jf_core::profile::ResumeFormat;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    fn build_minimal_docx(document_xml: &str) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut buf);
            let options = SimpleFileOptions::default();
            zip.start_file("word/document.xml", options)
                .expect("start word/document.xml");
            zip.write_all(document_xml.as_bytes())
                .expect("write word/document.xml");
            zip.finish().expect("finish zip");
        }
        buf.into_inner()
    }

    fn temp_test_path(file_name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let pid = std::process::id();
        std::env::temp_dir().join(format!("jf_resume_test_{pid}_{nanos}_{file_name}"))
    }

    #[test]
    fn normalizes_crlf_and_trims() {
        assert_eq!(
            normalize_plain_text("  hello\r\nworld \r\n "),
            "hello\nworld"
        );
    }

    #[test]
    fn normalizes_excessive_blank_lines_and_cr() {
        assert_eq!(
            normalize_plain_text("\r\n\r\n第一行  \r\r\r第二行\n\n\n\n  - 缩进项  \n\n"),
            "第一行\n\n第二行\n\n  - 缩进项"
        );
        assert_eq!(normalize_plain_text("   \r\n\t \n  "), "");
    }

    #[test]
    fn extracts_docx_bytes_from_minimal_zip() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r><w:t>姓名：张三</w:t></w:r>
    </w:p>
    <w:p>
      <w:r><w:t>熟悉 Rust </w:t></w:r>
      <w:r><w:t>&amp; 分布式系统</w:t></w:r>
    </w:p>
    <w:p/>
    <w:p>
      <w:r><w:t>工作年限：5年</w:t></w:r>
    </w:p>
  </w:body>
</w:document>"#;

        let bytes = build_minimal_docx(xml);
        let text = extract_docx_bytes(&bytes).expect("extract docx");
        assert_eq!(text, "姓名：张三\n熟悉 Rust & 分布式系统\n\n工作年限：5年");
    }

    #[test]
    fn extract_docx_bytes_rejects_empty_and_invalid_zip() {
        let empty_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>   </w:t></w:r></w:p></w:body>
</w:document>"#;
        let bytes = build_minimal_docx(empty_xml);
        assert!(matches!(
            extract_docx_bytes(&bytes),
            Err(ResumeError::EmptyInput)
        ));

        assert!(matches!(
            extract_docx_bytes(b"not a zip archive"),
            Err(ResumeError::Parse(_))
        ));
    }

    #[test]
    fn extract_from_path_supports_md_and_txt() {
        let md_path = temp_test_path("resume.MD");
        std::fs::write(&md_path, "# 个人简历\r\n\r\n- Rust 后端工程师\r\n").expect("write md");
        let (fmt, text) = extract_from_path(&md_path).expect("extract md");
        let _ = std::fs::remove_file(&md_path);
        assert_eq!(fmt, ResumeFormat::Markdown);
        assert_eq!(text, "# 个人简历\n\n- Rust 后端工程师");

        let txt_path = temp_test_path("resume.txt");
        std::fs::write(&txt_path, "  纯文本简历内容\r\n第二行  ").expect("write txt");
        let (fmt, text) = extract_from_path(&txt_path).expect("extract txt");
        let _ = std::fs::remove_file(&txt_path);
        assert_eq!(fmt, ResumeFormat::PlainText);
        assert_eq!(text, "纯文本简历内容\n第二行");
    }

    #[test]
    fn extract_from_path_supports_docx_file() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body><w:p><w:r><w:t>DOCX 文件测试</w:t></w:r></w:p></w:body>
</w:document>"#;
        let docx_path = temp_test_path("resume.Docx");
        std::fs::write(&docx_path, build_minimal_docx(xml)).expect("write docx");
        let (fmt, text) = extract_from_path(&docx_path).expect("extract docx file");
        let _ = std::fs::remove_file(&docx_path);
        assert_eq!(fmt, ResumeFormat::Docx);
        assert_eq!(text, "DOCX 文件测试");
    }

    #[test]
    fn extract_from_path_rejects_unsupported_and_empty_files() {
        let unsupported = temp_test_path("resume.rtf");
        assert!(matches!(
            extract_from_path(&unsupported),
            Err(ResumeError::UnsupportedFormat(ext)) if ext == "rtf"
        ));

        let no_ext = temp_test_path("resume_no_ext");
        assert!(matches!(
            extract_from_path(&no_ext),
            Err(ResumeError::UnsupportedFormat(_))
        ));

        let empty_path = temp_test_path("empty.txt");
        std::fs::write(&empty_path, "   \r\n\t\n  ").expect("write empty");
        let res = extract_from_path(&empty_path);
        let _ = std::fs::remove_file(&empty_path);
        assert!(matches!(res, Err(ResumeError::EmptyInput)));
    }

    #[test]
    fn redact_pii_masks_phones_emails_id_cards_and_names() {
        let input = "\
姓名：张三  性别：男
电话：13800138000 / 139-0013-9000 / 186 1234 5678
邮箱：zhangsan.dev@example.com，备用 13800138000@163.com
身份证：11010119900101123X
简介：张三有 5 年 Rust 服务端开发经验。";

        let report = redact_pii(input, Some("张三"));
        assert_eq!(
            report.counts,
            RedactCounts {
                phones: 3,
                emails: 2,
                id_cards: 1,
                names: 2,
            }
        );
        assert_eq!(
            report.redacted_text,
            "\
姓名：[已脱敏姓名]  性别：男
电话：[已脱敏手机号] / [已脱敏手机号] / [已脱敏手机号]
邮箱：[已脱敏邮箱]，备用 [已脱敏邮箱]
身份证：[已脱敏证件号]
简介：[已脱敏姓名]有 5 年 Rust 服务端开发经验。"
        );
    }

    #[test]
    fn redact_pii_handles_ascii_colon_name_field_and_short_explicit_name() {
        let input = "姓名: 李四 | 学历：本科\n李四熟悉 Kubernetes，单字李不应被替换。";
        let report = redact_pii(input, Some("李"));
        assert_eq!(
            report.counts,
            RedactCounts {
                phones: 0,
                emails: 0,
                id_cards: 0,
                names: 1,
            }
        );
        assert_eq!(
            report.redacted_text,
            "姓名: [已脱敏姓名] | 学历：本科\n李四熟悉 Kubernetes，单字李不应被替换。"
        );
    }

    #[test]
    fn redact_pii_leaves_clean_text_untouched() {
        let input =
            "求职意向：高级 Rust 后端工程师\n经验：2020-2025 负责高并发撮合引擎与分布式存储。";
        let report = redact_pii(input, None);
        assert_eq!(report.counts, RedactCounts::default());
        assert_eq!(report.redacted_text, input);
    }
}
