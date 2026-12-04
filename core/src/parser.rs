//! TXT / EPUB 解析：编码探测 + 章节切分。
//!
//! 编码策略：UTF-8（含 BOM）优先，失败则用 GB18030 兜底（GBK 的超集），
//! 确定性解码，不需要猜测型探测库。

use std::io::{Read, Seek};
use std::path::Path;
use std::sync::OnceLock;

use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;

use crate::{CoreError, Result};

// ---------- 编码 ----------

/// UTF-8 BOM 开头则按 UTF-8 解码；否则先试 UTF-8，失败用 GB18030 兜底。
pub fn decode_bytes(raw: &[u8]) -> String {
    let without_bom = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw);
    if raw.len() != without_bom.len() {
        // 有 BOM：确定是 UTF-8
        return String::from_utf8_lossy(without_bom).into_owned();
    }
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::GB18030.decode(raw);
            cow.into_owned()
        }
    }
}

// ---------- TXT 分章 ----------

fn chapter_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?m)^\s*(第[0-9０-９零〇一二三四五六七八九十百千两]+章[^\n]*)[ \t]*$").unwrap()
    })
}

/// 把整本小说文本切成 [(章节标题, 章节正文), ...]。
/// 无章节标题 → 整本作为单一「正文」章；首章之前的内容保留为「卷首」。
pub fn split_chapters(text: &str) -> Vec<(String, String)> {
    let re = chapter_re();
    let matches: Vec<_> = re.captures_iter(text).collect();
    if matches.is_empty() {
        return vec![("正文".to_string(), text.trim().to_string())];
    }

    let mut chapters = Vec::new();
    let preamble = text[..matches[0].get(0).unwrap().start()].trim();
    if !preamble.is_empty() {
        chapters.push(("卷首".to_string(), preamble.to_string()));
    }

    for (i, m) in matches.iter().enumerate() {
        let title = m.get(1).unwrap().as_str().trim().to_string();
        let start = m.get(0).unwrap().end();
        let end = if i + 1 < matches.len() {
            matches[i + 1].get(0).unwrap().start()
        } else {
            text.len()
        };
        chapters.push((title, text[start..end].trim().to_string()));
    }
    chapters
}

pub fn parse_txt(path: &Path) -> Result<(String, Vec<(String, String)>)> {
    let raw = std::fs::read(path)?;
    let title = file_stem(path);
    Ok((title, split_chapters(&decode_bytes(&raw))))
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "未命名".to_string())
}

// ---------- EPUB ----------

/// EPUB 本质是 zip 包：META-INF/container.xml 指向 OPF 索引，
/// OPF 里 manifest 是文件清单、spine 是阅读顺序，每章一个 xhtml。
pub fn parse_epub<R: Read + Seek>(reader: R, fallback_title: &str) -> Result<(String, Vec<(String, String)>)> {
    let mut z = zip::ZipArchive::new(reader)?;

    let container = read_zip_text(&mut z, "META-INF/container.xml")?;
    let opf_path = find_rootfile_path(&container)?;
    let base = opf_path
        .rfind('/')
        .map(|i| &opf_path[..i])
        .unwrap_or("");

    let opf = read_zip_text(&mut z, &opf_path)?;
    let opf_info = parse_opf(&opf);

    let title = if opf_info.title.is_empty() {
        fallback_title.to_string()
    } else {
        opf_info.title
    };

    let mut chapters = Vec::new();
    for idref in &opf_info.spine {
        let Some(href) = opf_info.manifest.get(idref) else { continue };
        let full = if base.is_empty() {
            href.clone()
        } else {
            format!("{}/{}", base, href)
        };
        let Ok(html) = read_zip_text(&mut z, &full) else { continue };
        let (heading, text) = html_to_text(&html);
        if text.is_empty() {
            continue;
        }
        let title = heading.unwrap_or_else(|| format!("第 {} 节", chapters.len() + 1));
        chapters.push((title, text));
    }

    if chapters.is_empty() {
        return Err(CoreError::EmptyEpub);
    }
    Ok((title, chapters))
}

fn read_zip_text<R: Read + Seek>(z: &mut zip::ZipArchive<R>, name: &str) -> Result<String> {
    let mut f = z.by_name(name).map_err(|e| match e {
        zip::result::ZipError::FileNotFound => {
            CoreError::BadEpub(format!("缺少文件 {name}"))
        }
        other => CoreError::Zip(other),
    })?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(decode_bytes(&buf))
}

/// 从 container.xml 里找 rootfile 的 full-path（即 OPF 索引的位置）。
fn find_rootfile_path(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) => {
                if e.local_name().as_ref() == b"rootfile" {
                    for attr in e.attributes().with_checks(false).flatten() {
                        if attr.key.local_name().as_ref() == b"full-path" {
                            let v = attr
                                .decode_and_unescape_value(reader.decoder())
                                .map_err(|err| CoreError::BadEpub(err.to_string()))?;
                            return Ok(v.into_owned());
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(CoreError::BadEpub(e.to_string())),
            _ => {}
        }
    }
    Err(CoreError::BadEpub("container.xml 里没有 rootfile".into()))
}

struct OpfInfo {
    title: String,
    manifest: std::collections::HashMap<String, String>, // id -> href
    spine: Vec<String>,                                  // idref 按阅读顺序
}

/// 解析 OPF：书名（dc:title）、manifest（id→href）、spine（idref 顺序）。
fn parse_opf(xml: &str) -> OpfInfo {
    let mut info = OpfInfo {
        title: String::new(),
        manifest: std::collections::HashMap::new(),
        spine: Vec::new(),
    };
    let mut reader = Reader::from_str(xml);
    let mut in_dc_title = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                match e.local_name().as_ref() {
                    b"title" => in_dc_title = true,
                    b"item" => {
                        let mut id = String::new();
                        let mut href = String::new();
                        for attr in e.attributes().with_checks(false).flatten() {
                            let v = attr
                                .decode_and_unescape_value(reader.decoder())
                                .unwrap_or_default()
                                .into_owned();
                            match attr.key.local_name().as_ref() {
                                b"id" => id = v,
                                b"href" => href = v,
                                _ => {}
                            }
                        }
                        if !id.is_empty() {
                            info.manifest.insert(id, href);
                        }
                    }
                    b"itemref" => {
                        for attr in e.attributes().with_checks(false).flatten() {
                            if attr.key.local_name().as_ref() == b"idref" {
                                let v = attr
                                    .decode_and_unescape_value(reader.decoder())
                                    .unwrap_or_default()
                                    .into_owned();
                                info.spine.push(v);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                if e.local_name().as_ref() == b"title" {
                    in_dc_title = false;
                }
            }
            Ok(Event::Text(t)) => {
                if in_dc_title && info.title.is_empty() {
                    if let Ok(s) = t.decode() {
                        info.title = s.trim().to_string();
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    info
}

/// 从一章的 HTML 中提取纯文本，并记住遇到的第一个 h1-h3 作为章节标题。
/// 手写的小型状态机：跳过 script/style，块级标签换成换行。
fn html_to_text(html: &str) -> (Option<String>, String) {
    const BLOCK_TAGS: &[&str] = &[
        "p", "div", "br", "li", "section", "tr", "h1", "h2", "h3", "h4", "h5", "h6",
    ];
    const HEADING_TAGS: &[&str] = &["h1", "h2", "h3"];

    let mut parts = String::new();
    let mut heading: Option<String> = None;
    let mut skip_depth = 0usize; // 在 script/style 内部
    let mut in_heading = false;
    let mut heading_buf = String::new();

    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        let text = &rest[..lt];
        if skip_depth == 0 {
            parts.push_str(text);
            if in_heading && heading.is_none() {
                heading_buf.push_str(text);
            }
        }
        let Some(gt) = rest[lt..].find('>') else { break };
        let tag_raw = &rest[lt + 1..lt + gt];
        let tag = tag_raw
            .trim_start_matches('/')
            .split(|c: char| c == ' ' || c == '/' || c == '\t')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_close = tag_raw.trim_start().starts_with('/');
        let is_self_close = tag_raw.trim_end().ends_with('/');

        match tag.as_str() {
            "script" | "style" => {
                if is_close {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !is_self_close {
                    skip_depth += 1;
                }
            }
            t if HEADING_TAGS.contains(&t) => {
                if is_close {
                    in_heading = false;
                    if heading.is_none() && !heading_buf.trim().is_empty() {
                        heading = Some(heading_buf.trim().to_string());
                    }
                } else {
                    in_heading = true;
                    heading_buf.clear();
                }
                parts.push('\n');
            }
            t if BLOCK_TAGS.contains(&t) => parts.push('\n'),
            _ => {}
        }
        rest = &rest[lt + gt + 1..];
    }
    if skip_depth == 0 {
        parts.push_str(rest);
    }

    // 压缩空白：行内多空格合一，多余空行合一
    let mut text = String::with_capacity(parts.len());
    let mut last_blank = false;
    for line in parts.lines() {
        let line = line.trim();
        if line.is_empty() {
            if !last_blank && !text.is_empty() {
                text.push('\n');
            }
            last_blank = true;
        } else {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(line);
            text.push('\n');
            last_blank = false;
        }
    }
    (heading, text.trim().to_string())
}

// ---------- 统一入口 ----------

/// 按扩展名选择解析器（.epub / 其余按 TXT）。
pub fn parse_file(path: &Path) -> Result<(String, Vec<(String, String)>)> {
    let is_epub = path
        .extension()
        .map(|e| e.to_string_lossy().eq_ignore_ascii_case("epub"))
        .unwrap_or(false);
    if is_epub {
        let f = std::fs::File::open(path)?;
        parse_epub(f, &file_stem(path))
    } else {
        parse_txt(path)
    }
}

/// 网页上传场景：只有文件名和字节内容。
pub fn parse_bytes(filename: &str, raw: &[u8]) -> Result<(String, Vec<(String, String)>)> {
    let stem = Path::new(filename)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "未命名".to_string());
    if filename.to_ascii_lowercase().ends_with(".epub") {
        parse_epub(std::io::Cursor::new(raw), &stem)
    } else {
        Ok((stem, split_chapters(&decode_bytes(raw))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "序：写在前面\n\n第一章 风起\n正文一。\n\n第二章 云涌\n正文二。\n第叁章不算数\n第三章 回头\n正文三。";

    // ----- 编码 -----
    #[test]
    fn decode_utf8() {
        assert_eq!(decode_bytes("你好，世界".as_bytes()), "你好，世界");
    }

    #[test]
    fn decode_utf8_bom() {
        assert_eq!(decode_bytes("带bom的书".as_bytes()), "带bom的书"); // as_bytes 无 BOM
        let mut bom = b"\xEF\xBB\xBF".to_vec();
        bom.extend_from_slice("带bom的书".as_bytes());
        assert_eq!(decode_bytes(&bom), "带bom的书");
    }

    #[test]
    fn decode_gbk() {
        let (gbk, _, _) = encoding_rs::GB18030.encode("简体中文書");
        assert_eq!(decode_bytes(&gbk), "简体中文書");
    }

    // ----- TXT 分章 -----
    #[test]
    fn split_basic() {
        let chapters = split_chapters(SAMPLE);
        let titles: Vec<&str> = chapters.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(titles, ["卷首", "第一章 风起", "第二章 云涌", "第三章 回头"]);
        assert_eq!(chapters[0].1, "序：写在前面");
        assert!(chapters[2].1.contains("第叁章不算数")); // 「叁」不在数字范围，属于上一章正文
    }

    #[test]
    fn split_no_preamble() {
        let chapters = split_chapters("第一章 直接开始\n内容");
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].0, "第一章 直接开始");
    }

    #[test]
    fn split_no_chapters_fallback() {
        let chapters = split_chapters("一整本没有章节标题的书。");
        assert_eq!(chapters, vec![("正文".to_string(), "一整本没有章节标题的书。".to_string())]);
    }

    #[test]
    fn split_fullwidth_and_chinese_digits() {
        assert_eq!(split_chapters("第１２章 全角\n内容")[0].0, "第１２章 全角");
        assert_eq!(split_chapters("第两百零三章 中式数字\n内容")[0].0, "第两百零三章 中式数字");
    }

    // ----- EPUB -----
    fn make_epub(title: &str, chapters: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opt = zip::write::SimpleFileOptions::default();
            z.start_file("META-INF/container.xml", opt).unwrap();
            z.write_all(br#"<?xml version="1.0"?>
<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#).unwrap();
            let manifest: String = (0..chapters.len())
                .map(|i| format!(r#"<item id="ch{i}" href="text/ch{i}.xhtml" media-type="application/xhtml+xml"/>"#))
                .collect();
            let spine: String = (0..chapters.len())
                .map(|i| format!(r#"<itemref idref="ch{i}"/>"#))
                .collect();
            z.start_file("OEBPS/content.opf", opt).unwrap();
            z.write_all(format!(
                r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title></metadata>
<manifest>{manifest}</manifest><spine>{spine}</spine></package>"#
            ).as_bytes()).unwrap();
            for (i, (heading, body)) in chapters.iter().enumerate() {
                z.start_file(format!("OEBPS/text/ch{i}.xhtml"), opt).unwrap();
                z.write_all(format!(
                    "<html><head><title>{heading}</title></head><body><h1>{heading}</h1>{body}</body></html>"
                ).as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn epub_basic() {
        let data = make_epub("测试EPUB", &[
            ("第一章 开始", "<p>第一段。</p><p>第二段。</p>"),
            ("第二章 继续", "<p>第二章内容。</p>"),
        ]);
        let (title, chapters) = parse_epub(std::io::Cursor::new(data), "兜底名").unwrap();
        assert_eq!(title, "测试EPUB");
        let titles: Vec<&str> = chapters.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(titles, ["第一章 开始", "第二章 继续"]);
        assert!(chapters[0].1.contains("第一段。"));
        assert!(!chapters[0].1.contains("<p>"));
    }

    #[test]
    fn epub_fallback_title_and_heading() {
        let data = make_epub("", &[("ignored", "<p>只有正文没有标题标签外的 h1</p>")]);
        // 无 dc:title 时用兜底名；但 h1 存在所以章节标题是 ignored
        let (title, chapters) = parse_epub(std::io::Cursor::new(data), "兜底名").unwrap();
        assert_eq!(title, "兜底名");
        assert_eq!(chapters[0].0, "ignored");
    }

    #[test]
    fn epub_empty_raises() {
        let data = make_epub("空", &[]);
        let err = parse_epub(std::io::Cursor::new(data), "空").unwrap_err();
        assert!(matches!(err, CoreError::EmptyEpub));
    }

    #[test]
    fn parse_bytes_dispatch() {
        let (t1, _) = parse_bytes("书.txt", "第一章 好\n内容".as_bytes()).unwrap();
        assert_eq!(t1, "书");
        let data = make_epub("上传的EPUB", &[("第一章 开始", "<p>内容</p>")]);
        let (t2, c2) = parse_bytes("上传.epub", &data).unwrap();
        assert_eq!(t2, "上传的EPUB");
        assert_eq!(c2.len(), 1);
    }
}
