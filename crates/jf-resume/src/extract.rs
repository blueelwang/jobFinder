//! 简历多格式文本抽取（PRD PF-1：PDF / DOCX / Markdown / 纯文本）。

use std::io::{Cursor, Read};
use std::path::Path;

use jf_core::profile::ResumeFormat;
use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use crate::error::ResumeError;

/// 规范化换行符并去除多余空行。
pub fn normalize_plain_text(raw: &str) -> String {
    let unified = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(unified.len());
    let mut consecutive_blank = 0usize;

    for line in unified.split('\n') {
        let trimmed_end = line.trim_end();
        if trimmed_end.is_empty() {
            consecutive_blank += 1;
            if consecutive_blank <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(trimmed_end);
            consecutive_blank = 0;
        }
    }

    out.trim().to_string()
}

/// 根据文件扩展名抽取简历纯文本并规范化。
///
/// 支持 `.pdf`、`.docx`、`.md` / `.markdown`、`.txt`（大小写不敏感）。
pub fn extract_from_path(path: &Path) -> Result<(ResumeFormat, String), ResumeError> {
    let format = detect_format(path)?;
    let raw = match format {
        ResumeFormat::Pdf => {
            std::fs::metadata(path).map_err(|e| ResumeError::Io(e.to_string()))?;
            pdf_extract::extract_text(path).map_err(|e| ResumeError::Parse(e.to_string()))?
        }
        ResumeFormat::Docx => {
            let bytes = std::fs::read(path).map_err(|e| ResumeError::Io(e.to_string()))?;
            return extract_docx_bytes(&bytes).map(|text| (format, text));
        }
        ResumeFormat::Markdown | ResumeFormat::PlainText => {
            std::fs::read_to_string(path).map_err(|e| ResumeError::Io(e.to_string()))?
        }
    };

    let normalized = normalize_plain_text(&raw);
    if normalized.is_empty() {
        return Err(ResumeError::EmptyInput);
    }
    Ok((format, normalized))
}

/// 从内存中的 DOCX 字节流抽取正文文本。
///
/// 读取 zip 内的 `word/document.xml`，提取 `<w:t>` 文本并在 `</w:p>` 处换行。
pub fn extract_docx_bytes(bytes: &[u8]) -> Result<String, ResumeError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|e| ResumeError::Parse(format!("无法解析 DOCX 压缩包: {e}")))?;

    let mut document_xml = archive
        .by_name("word/document.xml")
        .map_err(|e| ResumeError::Parse(format!("DOCX 缺少 word/document.xml: {e}")))?;

    let mut xml = String::new();
    document_xml
        .read_to_string(&mut xml)
        .map_err(|e| ResumeError::Parse(format!("读取 word/document.xml 失败: {e}")))?;

    let extracted = parse_docx_document_xml(&xml)?;
    let normalized = normalize_plain_text(&extracted);
    if normalized.is_empty() {
        return Err(ResumeError::EmptyInput);
    }
    Ok(normalized)
}

fn detect_format(path: &Path) -> Result<ResumeFormat, ResumeError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "pdf" => Ok(ResumeFormat::Pdf),
        "docx" => Ok(ResumeFormat::Docx),
        "md" | "markdown" => Ok(ResumeFormat::Markdown),
        "txt" => Ok(ResumeFormat::PlainText),
        other => Err(ResumeError::UnsupportedFormat(if other.is_empty() {
            "<none>".to_string()
        } else {
            other.to_string()
        })),
    }
}

fn parse_docx_document_xml(xml: &str) -> Result<String, ResumeError> {
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut in_text = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                if is_word_tag(e.name().as_ref(), b"t") {
                    in_text = true;
                }
            }
            Ok(Event::End(ref e)) => {
                let name = e.name();
                if is_word_tag(name.as_ref(), b"t") {
                    in_text = false;
                } else if is_word_tag(name.as_ref(), b"p") {
                    out.push('\n');
                }
            }
            Ok(Event::Empty(ref e)) => {
                let name = e.name();
                if is_word_tag(name.as_ref(), b"br")
                    || is_word_tag(name.as_ref(), b"cr")
                    || is_word_tag(name.as_ref(), b"p")
                {
                    out.push('\n');
                } else if is_word_tag(name.as_ref(), b"tab") {
                    out.push('\t');
                }
            }
            Ok(Event::Text(e)) if in_text => {
                let text = e
                    .unescape()
                    .map_err(|err| ResumeError::Parse(format!("XML 文本转义解析失败: {err}")))?;
                out.push_str(&text);
            }
            Ok(Event::CData(e)) if in_text => {
                let text = std::str::from_utf8(e.as_ref()).map_err(|err| {
                    ResumeError::Parse(format!("XML CDATA UTF-8 解析失败: {err}"))
                })?;
                out.push_str(text);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(err) => {
                return Err(ResumeError::Parse(format!("XML 解析失败: {err}")));
            }
        }
    }

    Ok(out)
}

fn is_word_tag(name: &[u8], local: &[u8]) -> bool {
    name == local
        || name
            .strip_prefix(b"w:")
            .is_some_and(|stripped| stripped == local)
}
