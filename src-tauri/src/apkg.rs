//! Imports text from Anki decks (.apkg) and text files in the Anki format (.txt).

use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read},
    path::Path,
    sync::LazyLock,
};

use regex::Regex;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use crate::{
    db::{normalize, Example, WordInput},
    error::{err, Result},
};

/// Protects from archives that unpack into a huge file.
const MAX_SIZE: u64 = 1 << 30;
const MAX_TEXT: u64 = 100 << 20;

#[derive(Serialize, Debug)]
pub struct NoteType {
    pub id: i64,
    pub name: String,
    pub fields: Vec<String>,
    pub notes: usize,
}

/// Anki field numbers for one note type.
#[derive(Deserialize, Clone, Debug)]
pub struct Mapping {
    pub notetype_id: i64,
    pub term: usize,
    pub translation: usize,
    pub transcription: Option<usize>,
    pub example: Option<usize>,
}

#[derive(Default, Debug)]
pub struct Converted {
    pub words: Vec<WordInput>,
    pub no_term: usize,
    pub no_translation: usize,
}

pub struct Package {
    conn: Connection,
    _dir: Option<TempDir>,
    /// Text file: translations are separated by commas, and the lines after the first one contain notes.
    text: bool,
    /// Deck name from the `#deck:` header.
    pub deck: Option<String>,
}

impl Package {
    pub fn open(path: &Path) -> Result<Package> {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
            return Package::open_text(path);
        }
        let Ok(mut zip) = zip::ZipArchive::new(File::open(path)?) else {
            return err("Cannot open the file: it is not an Anki deck (.apkg).");
        };
        // The order matters: next to anki21b there is an anki2 stub that says "update Anki".
        let Some(name) = ["collection.anki21b", "collection.anki21", "collection.anki2"]
            .into_iter()
            .find(|n| zip.index_for_name(n).is_some())
        else {
            return err("There is no Anki deck in the file.");
        };
        let dir = tempfile::tempdir()?;
        let db_path = dir.path().join("collection.db");
        let entry = zip.by_name(name)?;
        let mut out = File::create(&db_path)?;
        let size = if name.ends_with('b') {
            io::copy(&mut zstd::Decoder::new(entry)?.take(MAX_SIZE + 1), &mut out)?
        } else {
            io::copy(&mut entry.take(MAX_SIZE + 1), &mut out)?
        };
        if size > MAX_SIZE {
            return err("The deck is too big: its text takes more than 1 GB.");
        }
        drop(out);
        let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.create_collation("unicase", |a, b| normalize(a).cmp(&normalize(b)))?;
        Ok(Package { conn, _dir: Some(dir), text: false, deck: None })
    }

    /// Puts the notes into the same database as inside .apkg, so that the next steps are shared.
    fn open_text(path: &Path) -> Result<Package> {
        let mut bytes = Vec::new();
        File::open(path)?.take(MAX_TEXT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_TEXT {
            return err("The file is too big: more than 100 MB.");
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return err("Cannot read the file: save it in UTF-8 encoding.");
        };
        let text = text.trim_start_matches('\u{feff}');

        let (mut separator, mut html, mut deck) = (b'\t', true, None);
        let (mut name, mut columns) = (String::from("Text file"), None);
        for line in text.lines().take_while(|l| l.starts_with('#')) {
            let Some((key, value)) = line[1..].split_once(':') else { continue };
            match key.trim().to_lowercase().as_str() {
                "separator" => {
                    separator = match value.trim().to_lowercase().as_str() {
                        "tab" | "\\t" | "" => b'\t',
                        "comma" | "," => b',',
                        "semicolon" | ";" => b';',
                        "pipe" | "|" => b'|',
                        "colon" | ":" => b':',
                        "space" => b' ',
                        _ => return err(format!("Unknown separator in the file: {}", value.trim())),
                    }
                }
                "html" => html = !value.trim().eq_ignore_ascii_case("false"),
                "deck" => deck = Some(value.trim().to_string()).filter(|v| !v.is_empty()),
                "notetype" if !value.trim().is_empty() => name = value.trim().into(),
                "columns" => columns = Some(value),
                _ => {}
            }
        }
        // Quotes and lines with "#" are read the same way as in Anki.
        let reader = |text| {
            csv::ReaderBuilder::new()
                .has_headers(false)
                .flexible(true)
                .delimiter(separator)
                .comment(Some(b'#'))
                .from_reader(io::Cursor::new(text))
        };
        let mut fields: Vec<String> = Vec::new();
        if let Some(Ok(names)) = columns.and_then(|c: &str| reader(c).into_records().next()) {
            fields = names.iter().map(|f| f.trim().to_string()).collect();
        }

        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE notes (id INTEGER PRIMARY KEY, mid INTEGER, flds TEXT);
             CREATE TABLE notetypes (id INTEGER, name TEXT);
             CREATE TABLE fields (ntid INTEGER, ord INTEGER, name TEXT);",
        )?;
        let tx = conn.transaction()?;
        {
            let mut add = tx.prepare("INSERT INTO notes (mid, flds) VALUES (1, ?1)")?;
            for record in reader(text).into_records() {
                let Ok(record) = record else {
                    return err("Cannot parse the file.");
                };
                for i in fields.len()..record.len() {
                    fields.push(format!("Column {}", i + 1));
                }
                let values: Vec<String> = record
                    .iter()
                    .map(|v| if html { v.into() } else { html_escape::encode_text(v).replace('\n', "<br>") })
                    .collect();
                add.execute([values.join("\x1f")])?;
            }
            tx.execute("INSERT INTO notetypes VALUES (1, ?1)", [name])?;
            for (i, field) in fields.iter().enumerate() {
                tx.execute("INSERT INTO fields VALUES (1, ?1, ?2)", params![i as i64, field])?;
            }
        }
        tx.commit()?;
        Ok(Package { conn, _dir: None, text: true, deck })
    }

    pub fn note_types(&self) -> Result<Vec<NoteType>> {
        let mut counts: HashMap<i64, usize> = HashMap::new();
        let mut st = self.conn.prepare("SELECT mid, count(*) FROM notes GROUP BY mid")?;
        for row in st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))? {
            let (id, count) = row?;
            counts.insert(id, count);
        }
        let new_schema: bool = self.conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'notetypes'",
            [],
            |r| Ok(r.get::<_, i64>(0)? > 0),
        )?;
        let mut types = if new_schema { self.types_from_tables()? } else { self.types_from_json()? };
        types.retain_mut(|t| {
            t.notes = counts.get(&t.id).copied().unwrap_or(0);
            t.notes > 0
        });
        types.sort_by_key(|t| std::cmp::Reverse(t.notes));
        Ok(types)
    }

    fn types_from_tables(&self) -> Result<Vec<NoteType>> {
        let mut types = Vec::new();
        let mut st = self.conn.prepare("SELECT id, name FROM notetypes")?;
        let mut fields = self.conn.prepare("SELECT name FROM fields WHERE ntid = ?1 ORDER BY ord")?;
        for row in st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (id, name): (i64, String) = row?;
            let fields = fields.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            types.push(NoteType { id, name, fields, notes: 0 });
        }
        Ok(types)
    }

    fn types_from_json(&self) -> Result<Vec<NoteType>> {
        #[derive(Deserialize)]
        struct Model {
            name: String,
            flds: Vec<Field>,
        }
        #[derive(Deserialize)]
        struct Field {
            name: String,
            ord: i64,
        }
        let text: String = self.conn.query_row("SELECT models FROM col", [], |r| r.get(0))?;
        let models: HashMap<String, Model> = serde_json::from_str(&text)?;
        let mut types = Vec::new();
        for (id, mut model) in models {
            model.flds.sort_by_key(|f| f.ord);
            types.push(NoteType {
                id: id.parse()?,
                name: model.name,
                fields: model.flds.into_iter().map(|f| f.name).collect(),
                notes: 0,
            });
        }
        Ok(types)
    }

    /// `limit` sets the maximum number of ready words, for the preview.
    pub fn convert(&self, deck_id: i64, mappings: &[Mapping], limit: usize) -> Result<Converted> {
        let mut result = Converted::default();
        let mut st = self.conn.prepare("SELECT flds FROM notes WHERE mid = ?1 ORDER BY id")?;
        for m in mappings {
            let mut rows = st.query([m.notetype_id])?;
            while let Some(row) = rows.next()? {
                if result.words.len() >= limit {
                    return Ok(result);
                }
                let text: String = row.get(0)?;
                let fields: Vec<&str> = text.split('\x1f').collect();
                let field = |i: usize| clean(fields.get(i).copied().unwrap_or(""));
                let line = |i: Option<usize>| i.map(field).unwrap_or_default().replace('\n', " ");

                let term = line(Some(m.term));
                let translation = field(m.translation);
                let (translations, note) = if self.text {
                    let (first, rest) = translation.split_once('\n').unwrap_or((&translation, ""));
                    (split_list(first), rest.to_string())
                } else {
                    (split_trimmed(&translation, |c| c == '\n' || c == ';'), String::new())
                };
                if term.is_empty() {
                    result.no_term += 1;
                } else if translations.is_empty() {
                    result.no_translation += 1;
                } else {
                    let example = line(m.example);
                    result.words.push(WordInput {
                        deck_id,
                        term,
                        translations,
                        transcription: line(m.transcription),
                        note,
                        examples: if example.is_empty() {
                            vec![]
                        } else {
                            vec![Example { text: example, translation: String::new() }]
                        },
                        ..Default::default()
                    });
                }
            }
        }
        Ok(result)
    }
}

fn split_trimmed(text: &str, separator: impl FnMut(char) -> bool) -> Vec<String> {
    text.split(separator).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Splits by commas and semicolons, but not inside brackets: "hatch (in a floor, in a roof), cover".
fn split_list(text: &str) -> Vec<String> {
    let mut depth = 0usize;
    split_trimmed(text, |c| {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && matches!(c, ',' | ';')
    })
}

/// Keeps only the text of an Anki field.
fn clean(html: &str) -> String {
    static HIDDEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<style.*?</style>|<script.*?</script>|<!--.*?-->").unwrap());
    static MEDIA: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)\[sound:.*?\]|\[anki:tts.*?\[/anki:tts\]").unwrap());
    static CLOZE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)\{\{c\d+::(.*?)(?:::.*?)?\}\}").unwrap());
    static BREAK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</?(?:div|p|li|tr|ul|ol)\b[^>]*>").unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)</?[a-zA-Z][^>]*>").unwrap());

    let text = HIDDEN.replace_all(html, "");
    let text = MEDIA.replace_all(&text, "");
    let text = CLOZE.replace_all(&text, "$1");
    let text = text.replace(['\n', '\r'], " ");
    let text = BREAK.replace_all(&text, "\n");
    let text = TAG.replace_all(&text, "");
    let text = html_escape::decode_html_entities(&text);
    text.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const NOTES: &str = "CREATE TABLE notes (id INTEGER PRIMARY KEY, mid INTEGER, flds TEXT);";

    /// Builds an .apkg from files: (name, SQL).
    fn package(files: &[(&str, &str)]) -> (TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deck.apkg");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        for (i, (name, sql)) in files.iter().enumerate() {
            let db = dir.path().join(format!("{i}.db"));
            let conn = Connection::open(&db).unwrap();
            conn.create_collation("unicase", |a, b| a.cmp(b)).unwrap();
            conn.execute_batch(sql).unwrap();
            drop(conn);
            let mut bytes = std::fs::read(&db).unwrap();
            if name.ends_with('b') {
                bytes = zstd::encode_all(&bytes[..], 0).unwrap();
            }
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&bytes).unwrap();
        }
        zip.finish().unwrap();
        (dir, path)
    }

    fn legacy(note: &str) -> String {
        format!(
            r#"{NOTES} CREATE TABLE col (models TEXT);
            INSERT INTO col VALUES ('{{"7": {{"name": "Basic", "flds": [{{"name": "Back", "ord": 1}}, {{"name": "Front", "ord": 0}}]}}, "8": {{"name": "Unused", "flds": []}}}}');
            INSERT INTO notes (mid, flds) VALUES (7, '{note}' || char(31) || 'translation');"#
        )
    }

    fn modern() -> String {
        format!(
            "{NOTES}
            CREATE TABLE notetypes (id INTEGER PRIMARY KEY, name TEXT COLLATE unicase);
            CREATE UNIQUE INDEX i1 ON notetypes (name);
            CREATE TABLE fields (ntid INTEGER, ord INTEGER, name TEXT COLLATE unicase, PRIMARY KEY (ntid, ord)) WITHOUT ROWID;
            INSERT INTO notetypes VALUES (7, 'Basic');
            INSERT INTO fields VALUES (7, 1, 'Back'), (7, 0, 'Front');
            INSERT INTO notes (mid, flds) VALUES (7, 'modern' || char(31) || 'one<br>two; three'),
              (7, '<img src=x>' || char(31) || 'no term'), (7, 'no translation' || char(31) || '[sound:a.mp3]'), (7, 'one field');"
        )
    }

    const MAP: Mapping =
        Mapping { notetype_id: 7, term: 0, translation: 1, transcription: None, example: None };

    fn first_term(path: &Path) -> String {
        let p = Package::open(path).unwrap();
        let types = p.note_types().unwrap();
        assert_eq!(types.len(), 1);
        assert_eq!(types[0].fields, ["Front", "Back"]);
        p.convert(1, &[MAP], usize::MAX).unwrap().words[0].term.clone()
    }

    #[test]
    fn reads_all_formats_and_ignores_stub() {
        let (_a, old) = package(&[("collection.anki2", &legacy("old"))]);
        assert_eq!(first_term(&old), "old");
        let (_b, mid) =
            package(&[("collection.anki2", &legacy("stub")), ("collection.anki21", &legacy("mid"))]);
        assert_eq!(first_term(&mid), "mid");
        let (_c, new) =
            package(&[("collection.anki2", &legacy("stub")), ("collection.anki21b", &modern())]);
        assert_eq!(first_term(&new), "modern");
    }

    #[test]
    fn counts_skipped_notes_and_splits_translations() {
        let (_d, path) = package(&[("collection.anki21b", &modern())]);
        let c = Package::open(&path).unwrap().convert(1, &[MAP], usize::MAX).unwrap();
        assert_eq!((c.words.len(), c.no_term, c.no_translation), (1, 1, 2));
        assert_eq!(c.words[0].translations, ["one", "two", "three"]);
    }

    #[test]
    fn rejects_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.apkg");
        std::fs::write(&path, "not an archive").unwrap();
        assert!(Package::open(&path).is_err());
        let (_d, empty) = package(&[("other", "CREATE TABLE x (y)")]);
        assert!(Package::open(&empty).is_err());
    }

    fn text(content: &str) -> Result<Package> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("words.TXT");
        std::fs::write(&path, content).unwrap();
        Package::open(&path)
    }

    fn text_words(content: &str) -> Vec<WordInput> {
        let map = Mapping { notetype_id: 1, ..MAP };
        text(content).unwrap().convert(1, &[map], usize::MAX).unwrap().words
    }

    #[test]
    fn reads_text_file() {
        let content = "\u{feff}#separator:tab\r\n#html:true\r\n#deck:Aus dem Büchlein\r\n#notetype:Basic\r\n#tags:langtrainer book\r\n\
            a gale blows\tein Sturm weht, starker Wind weht\r\n\
            a hatch\tLuke, Öffnung (im Boden, im Dach)<br><b>noun</b>: Luke — usually a door, a cover.\r\n\
            ablution\t\r\n";
        let p = text(content).unwrap();
        assert_eq!(p.deck.as_deref(), Some("Aus dem Büchlein"));
        let types = p.note_types().unwrap();
        assert_eq!((types[0].name.as_str(), types[0].notes), ("Basic", 3));
        assert_eq!(types[0].fields, ["Column 1", "Column 2"]);
        let c = p.convert(1, &[Mapping { notetype_id: 1, ..MAP }], usize::MAX).unwrap();
        assert_eq!((c.words.len(), c.no_term, c.no_translation), (2, 0, 1));
        assert_eq!(c.words[0].term, "a gale blows");
        assert_eq!(c.words[0].translations, ["ein Sturm weht", "starker Wind weht"]);
        assert_eq!(c.words[1].translations, ["Luke", "Öffnung (im Boden, im Dach)"]);
        assert_eq!(c.words[1].note, "noun: Luke — usually a door, a cover.");
    }

    #[test]
    fn text_file_headers_and_quotes() {
        let w = text_words("#separator:Semicolon\n#html:false\na;\"<b>, \"\"x\"\"\nexplanation\"\n");
        assert_eq!(w[0].translations, ["<b>", "\"x\""]);
        assert_eq!(w[0].note, "explanation");
        let p = text("#columns:Word\tÜbersetzung\na\tb\n").unwrap();
        assert_eq!(p.note_types().unwrap()[0].fields, ["Word", "Übersetzung"]);
        assert!(text("#separator:äöü\na\tb").is_err());
        assert!(text("").unwrap().note_types().unwrap().is_empty());
    }

    #[test]
    fn cleans_html() {
        assert_eq!(clean("<b>to&nbsp;go</b> [sound:go.mp3]"), "to go");
        assert_eq!(clean("a &lt; b &amp; c"), "a < b & c");
        assert_eq!(clean("{{c1::Paris::city}} is {{c2::big}}"), "Paris is big");
        assert_eq!(clean("<div>one</div><div>two</div>"), "one\ntwo");
        assert_eq!(clean("<style>.a{}</style>x<!-- y -->"), "x");
        assert_eq!(clean("1 < 2"), "1 < 2");
    }

    /// Check with a real deck: APKG=/path/deck.apkg cargo test real_deck -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_deck() {
        let p = Package::open(Path::new(&std::env::var("APKG").unwrap())).unwrap();
        for t in p.note_types().unwrap() {
            let m = Mapping { notetype_id: t.id, ..MAP };
            let c = p.convert(1, &[m], usize::MAX).unwrap();
            println!("{t:?}\n  words {}, no term {}, no translation {}", c.words.len(), c.no_term, c.no_translation);
            for w in c.words.iter().take(3) {
                println!("  {} = {:?}", w.term, w.translations);
            }
        }
    }
}
