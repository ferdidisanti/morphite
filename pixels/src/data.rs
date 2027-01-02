//! CSV, TSV, JSON and XLSX writing. Every value is handled as text, so no digits or zeros are lost.

use csv::StringRecord;
use rayon::prelude::*;
use serde_core::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde_core::de::{Deserialize, DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt::Write;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use windows::Win32::Globalization::{CP_ACP, MB_PRECOMPOSED, MultiByteToWideChar};

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(what: &str) -> impl Fn(E) -> String + '_ {
    move |e| format!("{what}: {e}")
}

/// The rows that one thread writes at a time.
const PART: usize = 4096;

/// The cells of a table, one after the other in one piece of memory.
#[derive(Default)]
struct Rows {
    text: String,
    /// The end of each cell in the text.
    cells: Vec<usize>,
    /// The number of cells up to the end of each row.
    rows: Vec<usize>,
}

impl Rows {
    fn add(&mut self, cell: &str) {
        self.text += cell;
        self.end_cell();
    }

    fn end_cell(&mut self) {
        self.cells.push(self.text.len());
    }

    fn end_row(&mut self) {
        self.rows.push(self.cells.len());
    }

    fn row(&self, i: usize) -> impl ExactSizeIterator<Item = &str> {
        let start = |all: &[usize], i: usize| if i == 0 { 0 } else { all[i - 1] };
        (start(&self.rows, i)..self.rows[i]).map(move |c| &self.text[start(&self.cells, c)..self.cells[c]])
    }

    fn width(&self) -> usize {
        (0..self.rows.len()).map(|i| self.row(i).len()).max().unwrap_or(0)
    }

    /// Writes the rows from `first` in parts, on all cores.
    fn parts<T: Send>(&self, first: usize, write: impl Fn(Range<usize>) -> T + Sync) -> Vec<T> {
        let end = self.rows.len();
        if end <= PART {
            return vec![write(first..end)];
        }
        (first..end).into_par_iter().step_by(PART).map(|i| write(i..(i + PART).min(end))).collect()
    }
}

/// Writes the table in `src` in another format. `pool` gives the threads for a large one.
pub fn convert(pool: impl Fn() -> Arc<rayon::ThreadPool>, src: &Path, from: &str, to: &str, out: &Path) -> Res<()> {
    let file = std::fs::read(src).map_err(err("Cannot open the file"))?;
    let text = decode_text(&file);
    let rows = match from {
        "json" => rows_from_json(&text)?,
        "tsv" => parse(&text, b'\t')?,
        _ => parse(&text, guess_delimiter(&text))?,
    };
    if rows.rows.is_empty() {
        return Err("The file has no rows".into());
    }
    drop(text);
    drop(file);
    let make = || match to {
        "json" => json_from_rows(&rows),
        "tsv" => write(&rows, b'\t'),
        "csv" => write(&rows, b','),
        _ => xlsx(&rows).map(|x| vec![x]),
    };
    // A small table is done before the threads would start.
    let parts = if rows.rows.len() > PART { pool().install(make) } else { make() }?;
    let save = || {
        let mut file = std::fs::File::create(out)?;
        parts.iter().try_for_each(|p| std::io::Write::write_all(&mut file, p))
    };
    save().map_err(err("Cannot write the file"))
}

/// Reads UTF-8, UTF-16 with a byte order mark, or the Windows code page.
pub fn decode_text(bytes: &[u8]) -> Cow<'_, str> {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>()).into()
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => return wide(rest, u16::from_be_bytes),
        _ => {}
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.into(),
        Err(_) => unsafe {
            let len = MultiByteToWideChar(CP_ACP, MB_PRECOMPOSED, bytes, None);
            let mut buffer = vec![0; len as usize];
            MultiByteToWideChar(CP_ACP, MB_PRECOMPOSED, bytes, Some(&mut buffer));
            String::from_utf16_lossy(&buffer).into()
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
    let mut reader = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(delimiter).from_reader(text.as_bytes());
    let (mut rows, mut record) = (Rows::default(), StringRecord::new());
    while reader.read_record(&mut record).map_err(err("Cannot read the table"))? {
        record.iter().for_each(|cell| rows.add(cell));
        rows.end_row();
    }
    Ok(rows)
}

fn write(rows: &Rows, delimiter: u8) -> Res<Vec<Vec<u8>>> {
    let part = |range: Range<usize>| {
        let mut w = csv::WriterBuilder::new().flexible(true).delimiter(delimiter).from_writer(vec![]);
        for i in range {
            w.write_record(rows.row(i)).map_err(err("Cannot write the table"))?;
        }
        w.into_inner().map_err(err("Cannot write the table"))
    };
    rows.parts(0, part).into_iter().collect()
}

/// Writes one value of a record as the text of a cell. Lists and records in it stay JSON.
struct Cell<'a>(&'a mut String);

impl<'de> DeserializeSeed<'de> for Cell<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Cell<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a value")
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_bool<E>(self, v: bool) -> Result<(), E> {
        *self.0 += if v { "true" } else { "false" };
        Ok(())
    }
    fn visit_u64<E>(self, v: u64) -> Result<(), E> {
        let _ = write!(self.0, "{v}");
        Ok(())
    }
    fn visit_i64<E>(self, v: i64) -> Result<(), E> {
        let _ = write!(self.0, "{v}");
        Ok(())
    }
    fn visit_str<E>(self, v: &str) -> Result<(), E> {
        *self.0 += v;
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<(), A::Error> {
        *self.0 += &Value::deserialize(SeqAccessDeserializer::new(list))?.to_string();
        Ok(())
    }
    // Longer numbers and fractions come this way too, with all their digits.
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        *self.0 += &Value::deserialize(MapAccessDeserializer::new(map))?.to_string();
        Ok(())
    }
}

/// Reads a list of records or a list of lists. One record alone is a list of one.
#[derive(Default)]
struct Table {
    /// The first row stays empty until all names are known.
    rows: Rows,
    names: Vec<String>,
    /// The cells of the record that is read now.
    now: Vec<String>,
    kind: Option<Kind>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Lists,
    Records,
}

const NO_RECORDS: &str = "The JSON must be a list of records";

impl Table {
    fn record<'de, A: MapAccess<'de>>(&mut self, mut map: A) -> Result<(), A::Error> {
        self.now.iter_mut().for_each(String::clear);
        let mut next = 0;
        while let Some(key) = map.next_key::<Cow<str>>()? {
            // The names mostly come in the same order.
            let same = self.names.get(next).is_some_and(|n| *n == key);
            let at = if same { Some(next) } else { self.names.iter().position(|n| *n == key) }.unwrap_or_else(|| {
                self.names.push(key.into_owned());
                self.now.push(String::new());
                self.names.len() - 1
            });
            self.now[at].clear();
            map.next_value_seed(Cell(&mut self.now[at]))?;
            next = at + 1;
        }
        self.now.iter().for_each(|cell| self.rows.add(cell));
        self.rows.end_row();
        Ok(())
    }

    fn finish(self) -> Rows {
        if self.kind != Some(Kind::Records) {
            return self.rows;
        }
        let mut all = Rows::default();
        self.names.iter().for_each(|n| all.add(n));
        all.end_row();
        for i in 0..self.rows.rows.len() {
            // Names that only later records have are empty here.
            let row = self.rows.row(i);
            let missing = self.names.len() - row.len();
            row.chain(std::iter::repeat_n("", missing)).for_each(|cell| all.add(cell));
            all.end_row();
        }
        all
    }
}

/// One item of the list, or the whole file.
struct Item<'a>(&'a mut Table, bool);

impl<'de> DeserializeSeed<'de> for Item<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Item<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a record")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        let Item(table, whole) = self;
        if whole {
            while list.next_element_seed(Item(table, false))?.is_some() {}
            return Ok(());
        }
        if *table.kind.get_or_insert(Kind::Lists) != Kind::Lists {
            return Err(A::Error::custom(NO_RECORDS));
        }
        while list.next_element_seed(Cell(&mut table.rows.text))?.is_some() {
            table.rows.end_cell();
        }
        table.rows.end_row();
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        if *self.0.kind.get_or_insert(Kind::Records) != Kind::Records {
            return Err(A::Error::custom(NO_RECORDS));
        }
        self.0.record(map)
    }
}

fn rows_from_json(text: &str) -> Res<Rows> {
    let mut table = Table::default();
    let mut reader = serde_json::Deserializer::from_str(text);
    let read = Item(&mut table, true).deserialize(&mut reader).and_then(|_| reader.end());
    read.map_err(|e| if e.is_data() { NO_RECORDS.to_string() } else { format!("Cannot read the JSON: {e}") })?;
    Ok(table.finish())
}

fn json_from_rows(rows: &Rows) -> Res<Vec<Vec<u8>>> {
    let mut names: Vec<String> = vec![];
    let mut taken = HashSet::new();
    for i in 0..rows.width() {
        let base = rows.row(0).nth(i).filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| format!("column_{}", i + 1));
        let mut name = base.clone();
        let mut n = 2;
        while !taken.insert(name.clone()) {
            name = format!("{base}_{n}");
            n += 1;
        }
        names.push(name);
    }
    let quoted = |out: &mut Vec<u8>, text: &str| serde_json::to_writer(out, text).map_err(err("Cannot write the JSON"));
    // The names are the same in every record, so they are written once and copied.
    let mut keys = vec![];
    for (i, name) in names.iter().enumerate() {
        let mut key = if i == 0 { b"\n    ".to_vec() } else { b",\n    ".to_vec() };
        quoted(&mut key, name)?;
        key.extend(b": ");
        keys.push(key);
    }
    let part = |range: Range<usize>| {
        let mut out = vec![];
        for i in range {
            out.extend(if i == 1 { &b"\n  {"[..] } else { b",\n  {" });
            let row = rows.row(i);
            let empty = row.len() == 0;
            for (key, value) in keys.iter().zip(row) {
                out.extend(key);
                quoted(&mut out, value)?;
            }
            out.extend(if empty { &b"}"[..] } else { b"\n  }" });
        }
        Ok::<_, String>(out)
    };
    let mut all = vec![b"[".to_vec()];
    for part in rows.parts(1, part) {
        all.push(part?);
    }
    all.push(if rows.rows.len() > 1 { b"\n]".to_vec() } else { b"]".to_vec() });
    Ok(all)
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
    if rows.rows.len() > 1_048_576 || rows.width() > 16_384 {
        return Err("The table is larger than an Excel sheet allows".into());
    }
    if (0..rows.rows.len()).flat_map(|i| rows.row(i)).any(|c| c.len() > 32_767 && c.encode_utf16().count() > 32_767) {
        return Err("A cell is longer than Excel allows".into());
    }
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
    const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    // Rows and cells without a name follow each other in every program that reads the format.
    let part = |range: Range<usize>| {
        let mut sheet = String::new();
        for i in range {
            sheet += "<row>";
            let mut empty = 0;
            for value in rows.row(i) {
                if value.is_empty() {
                    empty += 1;
                    continue;
                }
                sheet.extend(std::iter::repeat_n("<c/>", std::mem::take(&mut empty)));
                let edge = value.starts_with(char::is_whitespace) || value.ends_with(char::is_whitespace);
                sheet += if edge { "<c t=\"inlineStr\"><is><t xml:space=\"preserve\">" } else { "<c t=\"inlineStr\"><is><t>" };
                xml(value, &mut sheet);
                sheet += "</t></is></c>";
            }
            sheet += "</row>";
        }
        sheet
    };
    let mut sheet = rows.parts(0, part);
    sheet[0].insert_str(0, &format!("{HEAD}<worksheet xmlns=\"{MAIN}\"><sheetData>"));
    *sheet.last_mut().unwrap() += "</sheetData></worksheet>";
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
        ("[Content_Types].xml", vec![types]),
        ("_rels/.rels", vec![links("xl/workbook.xml", "officeDocument")]),
        ("xl/workbook.xml", vec![book]),
        ("xl/_rels/workbook.xml.rels", vec![links("worksheets/sheet1.xml", "worksheet")]),
        ("xl/worksheets/sheet1.xml", sheet),
    ])
}

/// Each file comes in one or more pieces.
fn zip(parts: &[(&str, Vec<String>)]) -> Res<Vec<u8>> {
    let size = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(|_| "The sheet is over 4 GB".to_string());
    let mut out: Vec<u8> = vec![];
    let mut directory: Vec<u8> = vec![];
    for (name, text) in parts {
        // The strongest level takes too long for a large table.
        let level = if text.iter().map(String::len).sum::<usize>() < 4 << 20 { 12 } else { 6 };
        let packed = crate::pack::deflate_all(&text.iter().map(String::as_bytes).collect::<Vec<_>>(), level);
        let mut crc = libdeflater::Crc::new();
        text.iter().for_each(|t| crc.update(t.as_bytes()));
        // Version, UTF-8 flag, deflate, time, date (1980-01-01).
        let mut fields: Vec<u8> = [20u16, 0x0800, 8, 0, 0x21].iter().flat_map(|v| v.to_le_bytes()).collect();
        fields.extend(crc.sum().to_le_bytes());
        fields.extend(size(packed.len())?);
        fields.extend(size(text.iter().map(String::len).sum())?);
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

    fn cells(rows: &Rows) -> Vec<Vec<&str>> {
        (0..rows.rows.len()).map(|i| rows.row(i).collect()).collect()
    }

    #[test]
    fn csv_to_json_and_back_keeps_text() {
        let csv = "id,name,note\n007,\"Ñandú, SA\",\"two\nlines \"\"q\"\"\"\n12345678901234567890,x,\n";
        let rows = parse(csv, guess_delimiter(csv)).unwrap();
        let json = json_from_rows(&rows).unwrap().concat();
        assert_eq!(cells(&rows_from_json(std::str::from_utf8(&json).unwrap()).unwrap()), cells(&rows));
    }

    #[test]
    fn json_numbers_keep_every_digit() {
        let rows = rows_from_json(r#"[{"a":12345678901234567890.123456789,"b":null},{"c":[1, 2]}]"#).unwrap();
        let rows = cells(&rows);
        assert_eq!(rows[0], vec!["a", "b", "c"]);
        assert_eq!(rows[1], vec!["12345678901234567890.123456789", "", ""]);
        assert_eq!(rows[2], vec!["", "", "[1,2]"]);
    }

    #[test]
    fn json_of_other_kinds() {
        let read = |t| rows_from_json(t).map(|r| cells(&r).into_iter().map(|r| r.join("|")).collect::<Vec<_>>());
        assert_eq!(read(r#"[["a",1.50],[true,{"b": null}],[]]"#).unwrap(), ["a|1.50", "true|{\"b\":null}", ""]);
        assert_eq!(read(r#"{"b":"\u00e9","a":-1e9,"b":2}"#).unwrap(), ["b|a", "2|-1e+9"]);
        assert_eq!(read(r#"[{"a":1,"b":2},{"b":3},{"c":4,"a":5}]"#).unwrap(), ["a|b|c", "1|2|", "|3|", "5||4"]);
        assert_eq!(read("[]").unwrap(), [""; 0]);
        for bad in ["3", "[1]", "[[1],{}]", "[{},[1]]"] {
            assert_eq!(read(bad).unwrap_err(), NO_RECORDS);
        }
        assert!(read("[{]").unwrap_err().starts_with("Cannot read"));
    }

    #[test]
    fn duplicate_and_missing_headers_lose_nothing() {
        let json = json_from_rows(&parse("a,a,\n1,2,3,4\n", b',').unwrap()).unwrap().concat();
        let v: Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(v[0], serde_json::json!({"a":"1","a_2":"2","column_3":"3","column_4":"4"}));
    }

    #[test]
    fn finds_the_delimiter() {
        assert_eq!(guess_delimiter("a;b;\"c,d,e,f\"\n"), b';');
        assert_eq!(guess_delimiter("only"), b',');
    }

    #[test]
    fn sheets_keep_places_and_spaces() {
        let file = xlsx(&parse("a,,b&,\n, c ,\n,\n\"x\ny\",,,d\n", b',').unwrap()).unwrap();
        // The sheet is the last file in the ZIP.
        let name = b"xl/worksheets/sheet1.xml";
        let start = file.windows(name.len()).position(|w| w == name).unwrap() + name.len();
        let sheet = String::from_utf8(miniz_oxide::inflate::decompress_to_vec(&file[start..]).unwrap()).unwrap();
        let cell = |text: &str| format!("<c t=\"inlineStr\"><is><t>{text}</t></is></c>");
        let rows = [
            format!("<row>{}<c/>{}</row>", cell("a"), cell("b&amp;")),
            "<row><c/><c t=\"inlineStr\"><is><t xml:space=\"preserve\"> c </t></is></c></row>".into(),
            "<row></row>".into(),
            format!("<row>{}<c/><c/>{}</row>", cell("x\ny"), cell("d")),
        ];
        assert!(sheet.contains(&format!("<sheetData>{}</sheetData>", rows.concat())), "{sheet}");
    }
}
