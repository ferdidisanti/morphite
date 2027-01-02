//! CSV, TSV, JSON and XLSX writing. Every value is handled as text, so no digits or zeros are lost.

use super::{Res, err};
use serde_json::{Map, Value};
use std::path::Path;
use windows::Win32::Globalization::{CP_ACP, MB_PRECOMPOSED, MultiByteToWideChar};

type Rows = Vec<Vec<String>>;

pub fn convert(src: &Path, from: &str, to: &str, out: &Path) -> Res<()> {
    let text = decode_text(&std::fs::read(src).map_err(err("Cannot open the file"))?);
    let rows = match from {
        "json" => rows_from_json(&text)?,
        "tsv" => parse(&text, b'\t')?,
        _ => parse(&text, guess_delimiter(&text))?,
    };
    if rows.is_empty() {
        return Err("The file has no rows".into());
    }
    let bytes = match to {
        "json" => json_from_rows(rows)?,
        "tsv" => write(&rows, b'\t')?,
        "csv" => write(&rows, b',')?,
        _ => xlsx(&rows)?,
    };
    std::fs::write(out, bytes).map_err(err("Cannot write the file"))
}

/// Reads UTF-8, UTF-16 with a byte order mark, or the Windows code page.
pub fn decode_text(bytes: &[u8]) -> String {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>())
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => return wide(rest, u16::from_be_bytes),
        _ => {}
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => unsafe {
            let len = MultiByteToWideChar(CP_ACP, MB_PRECOMPOSED, bytes, None);
            let mut buffer = vec![0; len as usize];
            MultiByteToWideChar(CP_ACP, MB_PRECOMPOSED, bytes, Some(&mut buffer));
            String::from_utf16_lossy(&buffer)
        },
    }
}

/// Picks the separator that appears most in the first line. A file with one column counts as comma separated.
fn guess_delimiter(text: &str) -> u8 {
    let mut counts = [(b',', 0), (b';', 0), (b'\t', 0), (b'|', 0)];
    let mut quoted = false;
    for b in text.lines().next().unwrap_or("").bytes() {
        if b == b'"' {
            quoted = !quoted;
        } else if !quoted && let Some(c) = counts.iter_mut().find(|c| c.0 == b) {
            c.1 += 1;
        }
    }
    counts.iter().rev().max_by_key(|c| c.1).unwrap().0
}

fn parse(text: &str, delimiter: u8) -> Res<Rows> {
    csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(text.as_bytes())
        .records()
        .map(|r| Ok(r.map_err(err("Cannot read the table"))?.iter().map(String::from).collect()))
        .collect()
}

fn write(rows: &Rows, delimiter: u8) -> Res<Vec<u8>> {
    let mut w = csv::WriterBuilder::new().flexible(true).delimiter(delimiter).from_writer(vec![]);
    for r in rows {
        w.write_record(r).map_err(err("Cannot write the table"))?;
    }
    w.into_inner().map_err(err("Cannot write the table"))
}

fn cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn rows_from_json(text: &str) -> Res<Rows> {
    let value: Value = serde_json::from_str(text).map_err(err("Cannot read the JSON"))?;
    let list = match value {
        Value::Array(list) => list,
        Value::Object(_) => vec![value],
        _ => return Err("The JSON must be a list of records".into()),
    };
    if list.iter().all(Value::is_array) {
        return Ok(list.iter().filter_map(Value::as_array).map(|r| r.iter().map(cell).collect()).collect());
    }
    let mut columns: Map<String, Value> = Map::new();
    for item in &list {
        for key in item.as_object().ok_or("The JSON must be a list of records")?.keys() {
            columns.entry(key.clone()).or_insert(Value::Null);
        }
    }
    let mut rows = vec![columns.keys().cloned().collect::<Vec<_>>()];
    rows.extend(list.iter().map(|item| columns.keys().map(|k| item.get(k).map(cell).unwrap_or_default()).collect()));
    Ok(rows)
}

fn json_from_rows(mut rows: Rows) -> Res<Vec<u8>> {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let header = rows.remove(0);
    let mut names: Vec<String> = vec![];
    for i in 0..width {
        let base = header.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("column_{}", i + 1));
        let mut name = base.clone();
        let mut n = 2;
        while names.contains(&name) {
            name = format!("{base}_{n}");
            n += 1;
        }
        names.push(name);
    }
    let records: Vec<Value> = rows
        .into_iter()
        .map(|r| Value::Object(names.iter().cloned().zip(r.into_iter().map(Value::String)).collect()))
        .collect();
    serde_json::to_vec_pretty(&records).map_err(err("Cannot write the JSON"))
}

fn column_name(mut i: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            return name;
        }
        i = i / 26 - 1;
    }
}

/// Escapes text for XML. Excel reads `_x000B_` as the character with that code.
fn xml(text: &str, out: &mut String) {
    for (i, c) in text.char_indices() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' => out.push(c),
            '\0'..='\x1F' | '\u{FFFE}' | '\u{FFFF}' => out.push_str(&format!("_x{:04X}_", c as u32)),
            '_' if is_escape(&text.as_bytes()[i..]) => out.push_str("_x005F_"),
            _ => out.push(c),
        }
    }
}

fn is_escape(b: &[u8]) -> bool {
    b.len() >= 7 && b[1] == b'x' && b[6] == b'_' && b[2..6].iter().all(u8::is_ascii_hexdigit)
}

fn xlsx(rows: &Rows) -> Res<Vec<u8>> {
    if rows.len() > 1_048_576 || rows.iter().any(|r| r.len() > 16_384) {
        return Err("The table is larger than an Excel sheet allows".into());
    }
    if rows.iter().flatten().any(|c| c.encode_utf16().count() > 32_767) {
        return Err("A cell is longer than Excel allows".into());
    }
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
    const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let mut sheet = format!("{HEAD}<worksheet xmlns=\"{MAIN}\"><sheetData>");
    for (y, row) in rows.iter().enumerate() {
        sheet += &format!("<row r=\"{}\">", y + 1);
        for (x, value) in row.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            sheet += &format!("<c r=\"{}{}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">", column_name(x), y + 1);
            xml(value, &mut sheet);
            sheet += "</t></is></c>";
        }
        sheet += "</row>";
    }
    sheet += "</sheetData></worksheet>";
    let links = |target: &str, kind: &str| {
        format!(
            "{HEAD}<Relationships xmlns=\"{PKG}/relationships\">\
             <Relationship Id=\"rId1\" Type=\"{REL}/{kind}\" Target=\"{target}\"/></Relationships>"
        )
    };
    let types = format!(
        "{HEAD}<Types xmlns=\"{PKG}/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"{TYPE}.sheet.main+xml\"/>\
         <Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"{TYPE}.worksheet+xml\"/></Types>"
    );
    let book = format!(
        "{HEAD}<workbook xmlns=\"{MAIN}\" xmlns:r=\"{REL}\"><sheets>\
         <sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
    );
    zip(&[
        ("[Content_Types].xml", types),
        ("_rels/.rels", links("xl/workbook.xml", "officeDocument")),
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", links("worksheets/sheet1.xml", "worksheet")),
        ("xl/worksheets/sheet1.xml", sheet),
    ])
}

fn zip(parts: &[(&str, String)]) -> Res<Vec<u8>> {
    let size = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(|_| "The sheet is over 4 GB".to_string());
    let mut out: Vec<u8> = vec![];
    let mut directory: Vec<u8> = vec![];
    for (name, text) in parts {
        let packed = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6);
        // Version, UTF-8 flag, deflate, time, date (1980-01-01).
        let mut fields: Vec<u8> = [20u16, 0x0800, 8, 0, 0x21].iter().flat_map(|v| v.to_le_bytes()).collect();
        fields.extend(crc32fast::hash(text.as_bytes()).to_le_bytes());
        fields.extend(size(packed.len())?);
        fields.extend(size(text.len())?);
        fields.extend((name.len() as u16).to_le_bytes());
        fields.extend([0, 0]);
        directory.extend(b"PK\x01\x02\x14\x00");
        directory.extend(&fields);
        directory.extend([0; 10]);
        directory.extend(size(out.len())?);
        directory.extend(name.as_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&fields);
        out.extend(name.as_bytes());
        out.extend(packed);
    }
    let start = size(out.len())?;
    let count = (parts.len() as u16).to_le_bytes();
    out.extend(&directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count);
    out.extend(count);
    out.extend(size(directory.len())?);
    out.extend(start);
    out.extend([0, 0]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_to_json_and_back_keeps_text() {
        let csv = "id,name,note\n007,\"Ñandú, SA\",\"two\nlines \"\"q\"\"\"\n12345678901234567890,x,\n";
        let rows = parse(csv, guess_delimiter(csv)).unwrap();
        let json = json_from_rows(rows.clone()).unwrap();
        assert_eq!(rows_from_json(std::str::from_utf8(&json).unwrap()).unwrap(), rows);
    }

    #[test]
    fn json_numbers_keep_every_digit() {
        let rows = rows_from_json(r#"[{"a":12345678901234567890.123456789,"b":null},{"c":[1,2]}]"#).unwrap();
        assert_eq!(rows[0], ["a", "b", "c"]);
        assert_eq!(rows[1], ["12345678901234567890.123456789", "", ""]);
        assert_eq!(rows[2], ["", "", "[1,2]"]);
    }

    #[test]
    fn duplicate_and_missing_headers_lose_nothing() {
        let json = json_from_rows(parse("a,a,\n1,2,3,4\n", b',').unwrap()).unwrap();
        let v: Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(v[0], serde_json::json!({"a":"1","a_2":"2","column_3":"3","column_4":"4"}));
    }

    #[test]
    fn finds_the_delimiter() {
        assert_eq!(guess_delimiter("a;b;\"c,d,e,f\"\n"), b';');
        assert_eq!(guess_delimiter("only"), b',');
    }

    #[test]
    fn column_names() {
        assert_eq!([0, 25, 26, 701, 702].map(column_name), ["A", "Z", "AA", "ZZ", "AAA"]);
    }
}
