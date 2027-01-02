//! Markdown, HTML and text. Microsoft Edge prints the pages with its network access blocked.

use super::{Job, Res, data::decode_text, err, process};
use std::path::Path;

const STYLE: &str = "body{font:11pt/1.5 'Segoe UI',sans-serif;max-width:46em;margin:auto;color:#111}\
pre,code{font-family:Consolas,monospace;font-size:.92em}pre{background:#f5f5f5;padding:.8em;white-space:pre-wrap}\
table{border-collapse:collapse}td,th{border:1px solid #bbb;padding:.3em .6em}img{max-width:100%}\
blockquote{border-left:3px solid #bbb;margin-left:0;padding-left:1em;color:#444}";

const TEXT_STYLE: &str =
    "pre{font:10pt/1.4 Consolas,monospace;white-space:pre-wrap;overflow-wrap:anywhere;margin:0}";

fn read(path: &Path) -> Res<String> {
    Ok(decode_text(&std::fs::read(path).map_err(err("Cannot open the file"))?).into_owned())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A `file:` address for a path, with special characters encoded.
pub fn file_url(path: &Path) -> String {
    let mut url = String::from("file:///");
    for b in path.to_string_lossy().replace('\\', "/").bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => url.push(b as char),
            _ => url += &format!("%{b:02X}"),
        }
    }
    url
}

/// Makes relative links work from the temporary copy.
fn base_tag(job: &Job) -> String {
    let dir = job.src.parent().map(file_url).unwrap_or_default();
    format!("<base href=\"{}/\">", dir.trim_end_matches('/'))
}

/// Writes the Markdown file as a page. Temporary copies for Word or Edge cannot load remote content.
pub fn markdown_file(job: &Job, out: &Path, temporary: bool) -> Res<Option<String>> {
    use pulldown_cmark::{Options, Parser, html};
    let text = read(job.src)?;
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let mut body = String::new();
    html::push_html(&mut body, Parser::new_ext(&text, options));
    if temporary {
        body = block_remote(&body);
    }
    let base = if temporary { base_tag(job) } else { String::new() };
    let page = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">{base}<title>{}</title><style>{STYLE}</style></head>\n\
         <body>\n{body}</body></html>\n",
        escape(&job.stem)
    );
    std::fs::write(out, page).map_err(err("Cannot write the page"))?;
    Ok(None)
}

/// Writes a copy of an HTML file that Word can open without fetching anything from the network.
pub fn offline_copy(job: &Job, out: &Path) -> Res<()> {
    let page = format!("\u{FEFF}<meta charset=\"utf-8\">{}{}", base_tag(job), block_remote(&read(job.src)?));
    std::fs::write(out, page).map_err(err("Cannot write the page"))
}

/// Disables remote addresses that load by themselves. Links that the reader clicks stay as they are.
fn block_remote(page: &str) -> String {
    const LOADS: [&str; 7] = ["src=", "background=", "data=", "poster=", "srcset=", "url(", "@import"];
    let lower = page.to_ascii_lowercase();
    let mut out = String::with_capacity(page.len());
    let mut last = 0;
    for (i, _) in lower.match_indices("//") {
        let scheme = ["https:", "http:", "ftp:"].iter().find(|s| lower[..i].ends_with(**s)).map_or(0, |s| s.len());
        let start = i - scheme;
        if start < last {
            continue;
        }
        let before = lower[..start].trim_end_matches(['"', '\'', ' ', '\n', '\r', '\t']);
        let in_link_tag = before.ends_with("href=")
            && before.rfind('<').is_some_and(|t| before[t..].starts_with("<link") || before[t..].starts_with("<base"));
        if in_link_tag || LOADS.iter().any(|a| before.ends_with(a)) {
            out.push_str(&page[last..start]);
            out.push_str("blocked:");
            last = i + 2;
        }
    }
    out.push_str(&page[last..]);
    out
}

pub fn print_pdf(job: &Job, out: &Path) -> Res<Option<String>> {
    let copy = job.temp("page.html");
    let page = match job.from.id {
        "html" => job.src,
        "md" => {
            markdown_file(job, &copy, true)?;
            &copy
        }
        _ => {
            let text = format!(
                "<!DOCTYPE html><meta charset=\"utf-8\"><title>{}</title><style>{TEXT_STYLE}</style><pre>\n{}</pre>",
                escape(&job.stem),
                escape(&read(job.src)?)
            );
            std::fs::write(&copy, text).map_err(err("Cannot write the page"))?;
            &copy
        }
    };
    let edge = process::edge().ok_or("Microsoft Edge is missing")?;
    let option = |name: &str, path: &Path| {
        let mut o = std::ffi::OsString::from(name);
        o.push(path);
        o
    };
    (job.progress)(0.2);
    let mut cmd = process::command(edge);
    // All traffic goes to a closed local port, so the page cannot load or send anything.
    cmd.args([
        "--headless",
        "--disable-gpu",
        "--no-first-run",
        "--disable-extensions",
        "--disable-sync",
        "--disable-background-networking",
        "--disable-component-update",
        "--no-pdf-header-footer",
        "--proxy-server=127.0.0.1:9",
        "--proxy-bypass-list=<-loopback>",
        "--host-resolver-rules=MAP * ~NOTFOUND",
    ])
    .arg(option("--user-data-dir=", &job.temp("edge")))
    .arg(option("--print-to-pdf=", out))
    .arg(file_url(page));
    // Edge prints in a background process, so wait for the end of the PDF file.
    process::run_until(job, &mut cmd, || {
        std::fs::read(out).is_ok_and(|b| b.trim_ascii_end().ends_with(b"%%EOF"))
    })?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_remote_images_but_keeps_links() {
        let page = r#"<a href="https://a.b/c">x</a><img src="https://a.b/i.png"><IMG SRC='//a.b/j.png'><img src="k.png"><link rel=stylesheet href="http://a/s.css">"#;
        let safe = r#"<a href="https://a.b/c">x</a><img src="blocked:a.b/i.png"><IMG SRC='blocked:a.b/j.png'><img src="k.png"><link rel=stylesheet href="blocked:a/s.css">"#;
        assert_eq!(block_remote(page), safe);
    }

    #[test]
    fn encodes_file_urls() {
        assert_eq!(file_url(Path::new(r"C:\a b\ñ#.html")), "file:///C:/a%20b/%C3%B1%23.html");
    }
}
