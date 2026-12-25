//! The web cache of the Claude app on Windows: SQLite files that the app holds open and locked while it runs.
//! Only plain reads happen here, and only of the rows for one address. Nothing is copied, locked or changed.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Enough to find an answer from the last days, and an end for a file that makes no sense.
const MOST_PAGES: u32 = 6000;
const LARGEST_BODY: usize = 1 << 20;

/// The newest answers kept for this address, with or without a query, at most one from each file.
pub fn answers(folder: &Path, address: &str) -> Vec<Vec<u8>> {
    (0..8).map_while(|n| Database::open(&folder.join(format!("sqldb{n}")))).filter_map(|mut db| db.newest(address)).collect()
}

struct Database {
    file: File,
    /// Changes that are not in the file yet, and where in it each page's newest version is.
    log: Option<File>,
    logged: HashMap<u32, u64>,
    page_size: usize,
    usable: usize,
    pages_left: u32,
}

/// The start of a row, as far as it lies in the page itself.
struct Row {
    id: i64,
    start: Vec<u8>,
    size: usize,
    /// The page with the rest.
    more: u32,
}

impl Database {
    fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let head = read(&mut file, 0, 100)?;
        if !head.starts_with(b"SQLite format 3\0") {
            return None;
        }
        let page_size = match u16::from_be_bytes([head[16], head[17]]) {
            1 => 65536,
            n if n >= 512 && n.is_power_of_two() => n as usize,
            _ => return None,
        };
        let mut log = path.to_str().and_then(|p| File::open(format!("{p}-wal")).ok());
        let logged = log.as_mut().and_then(|log| logged_pages(log, page_size)).unwrap_or_default();
        Some(Self { file, log, logged, page_size, usable: page_size - head[20] as usize, pages_left: MOST_PAGES })
    }

    fn page(&mut self, number: u32) -> Option<Vec<u8>> {
        self.pages_left = self.pages_left.checked_sub(1)?;
        match (self.logged.get(&number), &mut self.log) {
            (Some(at), Some(log)) => read(log, *at, self.page_size),
            _ => read(&mut self.file, u64::from(number.checked_sub(1)?) * self.page_size as u64, self.page_size),
        }
    }

    fn newest(&mut self, address: &str) -> Option<Vec<u8>> {
        let mut tables = HashMap::new();
        self.newest_row(1, &mut |row| {
            let fields = fields(&row.start)?;
            if text(fields.first()?) == "table" {
                tables.insert(text(fields.get(1)?), (number(fields.get(3)?) as u32, columns(&text(fields.get(4)?))));
            }
            None::<()>
        });
        let (resources, columns) = tables.remove("resources")?;
        let place = |name: &str| columns.iter().position(|c| c == name);
        let (key, doomed) = (place("cache_key")?, place("doomed")?);
        let wanted = self.newest_row(resources, &mut |row| {
            let fields = fields(&row.start)?;
            let key = text(fields.get(key)?);
            let query = key.split_once(address)?.1;
            (number(fields.get(doomed)?) == 0 && (query.is_empty() || query.starts_with('?'))).then_some(row.id)
        })?;
        let (blobs, columns) = tables.remove("blobs")?;
        let place = |name: &str| columns.iter().position(|c| c == name);
        let (owner, start, blob) = (place("res_id")?, place("start")?, place("blob")?);
        self.pages_left = MOST_PAGES;
        let (row, before) = self.newest_row(blobs, &mut |row| {
            let fields = fields(&row.start)?;
            let is_it = number(fields.get(owner)?) == wanted && number(fields.get(start)?) == 0;
            let before = row.start.len() - fields.get(blob)?.1.len();
            is_it.then(|| (Row { start: row.start.clone(), ..*row }, before))
        })?;
        let mut body = self.whole(row)?;
        Some(body.split_off(before))
    }

    fn whole(&mut self, row: Row) -> Option<Vec<u8>> {
        let (mut all, mut next) = (row.start, row.more);
        if row.size > LARGEST_BODY {
            return None;
        }
        while all.len() < row.size {
            let page = self.page(next)?;
            next = u32_at(&page, 0)?;
            all.extend(page.get(4..self.usable.min(4 + row.size - all.len()))?);
        }
        Some(all)
    }

    /// Go through a table from its newest row back until `found` has an answer.
    fn newest_row<T>(&mut self, root: u32, found: &mut dyn FnMut(&Row) -> Option<T>) -> Option<T> {
        let mut waiting = vec![root];
        while let Some(number) = waiting.pop() {
            let page = self.page(number)?;
            let head = if number == 1 { 100 } else { 0 };
            let count = u16_at(&page, head + 3)?;
            match page[head] {
                5 => {
                    for n in 0..count {
                        waiting.push(u32_at(&page, u16_at(&page, head + 12 + 2 * n)?)?);
                    }
                    waiting.push(u32_at(&page, head + 8)?);
                }
                13 => {
                    for n in (0..count).rev() {
                        let row = self.row(&page, u16_at(&page, head + 8 + 2 * n)?)?;
                        if let Some(answer) = found(&row) {
                            return Some(answer);
                        }
                    }
                }
                _ => return None,
            }
        }
        None
    }

    fn row(&self, page: &[u8], at: usize) -> Option<Row> {
        let mut rest = page.get(at..)?;
        let size = usize::try_from(varint(&mut rest)?).ok()?;
        let id = varint(&mut rest)?;
        // How SQLite divides a row that does not fit into its page.
        let (most, least) = (self.usable - 35, (self.usable - 12) * 32 / 255 - 23);
        let here = match least + size.saturating_sub(least) % (self.usable - 4) {
            _ if size <= most => size,
            n if n <= most => n,
            _ => least,
        };
        let more = if here < size { u32_at(rest, here)? } else { 0 };
        Some(Row { id, start: rest.get(..here)?.to_vec(), size, more })
    }
}

/// Where the log has the newest version of each page, up to the last finished change.
fn logged_pages(log: &mut File, page_size: usize) -> Option<HashMap<u32, u64>> {
    let head = read(log, 0, 32)?;
    if u32_at(&head, 0)? & !1 != 0x377f_0682 || u32_at(&head, 8)? as usize != page_size {
        return None;
    }
    let (mut done, mut pending, mut at) = (HashMap::new(), Vec::new(), 32);
    while let Some(frame) = read(log, at, 24) {
        // Frames from before the log last started over have another mark.
        if frame[8..16] != head[16..24] {
            break;
        }
        pending.push((u32_at(&frame, 0)?, at + 24));
        if u32_at(&frame, 4)? != 0 {
            done.extend(pending.drain(..));
        }
        at += 24 + page_size as u64;
    }
    Some(done)
}

fn read(file: &mut File, at: u64, length: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; length];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn varint(bytes: &mut &[u8]) -> Option<i64> {
    let mut value = 0i64;
    for n in 0..9 {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        if n == 8 {
            return Some(value << 8 | i64::from(byte));
        }
        value = value << 7 | i64::from(byte & 0x7f);
        if byte < 0x80 {
            break;
        }
    }
    Some(value)
}

/// The type and the bytes of each value in a row. The last one may go on in other pages.
fn fields(row: &[u8]) -> Option<Vec<(i64, &[u8])>> {
    let mut rest = row;
    let size = usize::try_from(varint(&mut rest)?).ok()?;
    let mut kinds = row.get(row.len() - rest.len()..size)?;
    let mut values = row.get(size..)?;
    let mut out = Vec::new();
    while !kinds.is_empty() {
        let kind = varint(&mut kinds)?;
        let size = match kind {
            0 | 8 | 9 => 0,
            1..=4 => kind as usize,
            5 => 6,
            6 | 7 => 8,
            _ => usize::try_from((kind - 12) / 2).ok()?,
        };
        let (value, after) = values.split_at(size.min(values.len()));
        out.push((kind, value));
        values = after;
    }
    Some(out)
}

fn number(&(kind, bytes): &(i64, &[u8])) -> i64 {
    match kind {
        9 => 1,
        1..=6 => bytes.iter().skip(1).fold(bytes.first().map_or(0, |b| i64::from(*b as i8)), |n, b| n << 8 | i64::from(*b)),
        _ => 0,
    }
}

fn text(&(_, bytes): &(i64, &[u8])) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The names in "CREATE TABLE name(first INTEGER NOT NULL,second …)".
fn columns(sql: &str) -> Vec<String> {
    let inside = sql.split_once('(').map_or("", |(_, rest)| rest);
    inside.split(',').filter_map(|c| c.split_whitespace().next()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files that Chromium 159 wrote, copied while it was running, so that everything is still in the log.
    #[test]
    fn finds_an_answer_in_chromiums_cache() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cache");
        let address = |org: &str| format!("/api/organizations/{org}/usage");
        let found = answers(&folder, &address("00000000-0000-4000-8000-000000000000"));
        assert!(!found.is_empty());
        for body in found {
            assert_eq!(body[..4], [0x28, 0xb5, 0x2f, 0xfd]);
        }
        assert!(answers(&folder, &address("00000000-0000-4000-8000-000000000001")).is_empty());
    }
}
