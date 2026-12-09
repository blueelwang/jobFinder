//! 简历多格式文本抽取（PRD PF-1：PDF / DOCX / Markdown / 纯文本）。
//!
//! 针对 PDF 抽取：
//! - macOS 优先使用系统自带 `PDFKit`（经 `osascript -l JavaScript` 子进程 + 15 秒硬超时），
//!   100ms 级完成且原生支持中文 CJK 字体，避免纯 Rust `pdf-extract` 在复杂中文 CMap PDF 上卡死。
//! - 其次尝试 `pdftotext`（若已安装，15 秒硬超时）。
//! - 最后回退至 `pdf_extract::extract_text`（隔离在独立线程并带 12 秒硬超时与 panic 捕获）。

use std::io::{Cursor, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use jf_core::profile::ResumeFormat;
use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use crate::error::ResumeError;

const PDF_PROCESS_TIMEOUT: Duration = Duration::from_secs(15);
const PDF_RUST_FALLBACK_TIMEOUT: Duration = Duration::from_secs(12);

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
            extract_pdf_fast_with_timeout(path)?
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
        return Err(if format == ResumeFormat::Pdf {
            ResumeError::Parse(
                "未能从该 PDF 中提取到文字（可能是纯图片扫描版 PDF）。建议复制简历文字直接粘贴导入，或上传 Word (.docx) / Markdown 文件。"
                    .into(),
            )
        } else {
            ResumeError::EmptyInput
        });
    }
    Ok((format, normalized))
}

fn extract_pdf_fast_with_timeout(path: &Path) -> Result<String, ResumeError> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(text) = extract_pdf_via_macos_pdfkit(path, PDF_PROCESS_TIMEOUT) {
            return Ok(text);
        }
    }

    if let Ok(text) = extract_pdf_via_pdftotext(path, PDF_PROCESS_TIMEOUT)
        && !text.trim().is_empty()
    {
        return Ok(text);
    }

    extract_pdf_via_rust_fallback(path, PDF_RUST_FALLBACK_TIMEOUT)
}

#[cfg(target_os = "macos")]
fn extract_pdf_via_macos_pdfkit(path: &Path, timeout: Duration) -> Result<String, ResumeError> {
    const JXA_SCRIPT: &str = r#"
function run(argv) {
  ObjC.import("Foundation");
  ObjC.import("PDFKit");
  var url = $.NSURL.fileURLWithPath(argv[0]);
  var doc = $.PDFDocument.alloc.initWithURL(url);
  if (!doc || doc.isNil()) { throw new Error("PDFKit failed to open file"); }
  var s = doc.string;
  return (s && !s.isNil()) ? ObjC.unwrap(s) : "";
}
"#;
    let path_str = path.to_string_lossy().to_string();
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args(["-l", "JavaScript", "-e", JXA_SCRIPT, "--", &path_str]);
    run_command_with_timeout(cmd, timeout)
}

fn extract_pdf_via_pdftotext(path: &Path, timeout: Duration) -> Result<String, ResumeError> {
    let mut cmd = Command::new("pdftotext");
    cmd.arg("-layout").arg(path).arg("-");
    run_command_with_timeout(cmd, timeout)
}

fn run_command_with_timeout(mut cmd: Command, timeout: Duration) -> Result<String, ResumeError> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| ResumeError::Io(e.to_string()))?;

    let mut stdout = child.stdout.take();
    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut out) = stdout {
            let _ = out.read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = stdout_handle.join().unwrap_or_default();
                if status.success() {
                    return Ok(String::from_utf8_lossy(&bytes).into_owned());
                }
                return Err(ResumeError::Parse(format!(
                    "外部 PDF 解析进程退出失败（status: {status}）"
                )));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ResumeError::Parse(
                        "PDF 解析超时（已超过 15 秒），建议另存为 Word (.docx) 或直接复制简历文本粘贴导入。"
                            .into(),
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(ResumeError::Io(e.to_string()));
            }
        }
    }
}

fn extract_pdf_via_rust_fallback(path: &Path, timeout: Duration) -> Result<String, ResumeError> {
    let owned_path = path.to_path_buf();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| pdf_extract::extract_text(&owned_path));
        let mapped = match result {
            Ok(Ok(text)) => Ok(text),
            Ok(Err(e)) => Err(ResumeError::Parse(format!("PDF 解析失败: {e}"))),
            Err(_) => Err(ResumeError::Parse(
                "PDF 解析器内部异常，请尝试转为 Word (.docx) 或直接粘贴文本。".into(),
            )),
        };
        let _ = tx.send(mapped);
    });

    match rx.recv_timeout(timeout) {
        Ok(res) => res,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(ResumeError::Parse(
            "PDF 解析超时（该 PDF 可能包含复杂字体或排版），建议直接复制文字粘贴导入，或上传 Word (.docx) 文件。"
                .into(),
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(ResumeError::Parse(
            "PDF 解析线程异常中断，请尝试复制文本粘贴导入。".into(),
        )),
    }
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
