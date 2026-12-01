//! Read only the two collections used by the published v3 migration source.
//! Format reference: LiteDB v5 BasePage, HeaderPage, DataPage and DataBlock.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Number, Value};

const PAGE_SIZE: usize = 8192;
const PAGE_HEADER: usize = 32;
const BLOCK_HEADER: usize = 6;
const MAX_DOCUMENT_BYTES: usize = 1024 * 1024;
const MAX_RECORDS: usize = 16_384;
const MAX_BLOCKS: usize = MAX_RECORDS * 64;
const MAX_DEPTH: usize = 16;
const COLLECTIONS_OFFSET: usize = 192;
const HEADER: &[u8] = b"** This is a LiteDB file **";

pub type Document = Map<String, Value>;

#[derive(Default)]
pub struct Collections {
    pub projects: Vec<Document>,
    pub unity: Vec<Document>,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Address {
    page: usize,
    slot: u8,
}

struct Segment<'file> {
    collection: usize,
    continuation: bool,
    next: Option<Address>,
    data: &'file [u8],
}

pub fn read(bytes: &[u8]) -> Result<Collections> {
    ensure!(
        bytes.len().is_multiple_of(PAGE_SIZE),
        "invalid database length"
    );
    let mut pages = bytes.chunks_exact(PAGE_SIZE);
    let header = pages.next().context("missing database header")?;
    ensure!(
        header[..5] == [0, 0, 0, 0, 1] && &header[32..59] == HEADER && header[59] == 8,
        "unsupported database format"
    );
    ensure!(header[191] == 0, "uncommitted database state");
    let collections = document(&header[COLLECTIONS_OFFSET..], 0)?.0;
    let projects = collection_id(&collections, "projects", bytes)?;
    let unity = collection_id(&collections, "unityVersions", bytes)?;
    let last = u32_at(header, 64)?;
    ensure!(
        (last as usize) < bytes.len() / PAGE_SIZE,
        "missing database pages"
    );
    let mut by_address = BTreeMap::new();
    for (index, page) in pages.take(last as usize).enumerate() {
        let id = index + 1;
        ensure!(
            u32_at(page, 0)? as usize == id,
            "unexpected database page address"
        );
        if page[4] != 4 || page[23] == 0 {
            continue;
        }
        let collection = u32_at(page, 19)? as usize;
        if Some(collection) != projects && Some(collection) != unity {
            continue;
        }
        collect_segments(id, page, collection, &mut by_address)?;
        ensure!(by_address.len() <= MAX_BLOCKS, "too many database blocks");
    }
    let mut output = Collections::default();
    let mut consumed = BTreeSet::new();
    for (&address, segment) in &by_address {
        if segment.continuation {
            continue;
        }
        let records = if Some(segment.collection) == projects {
            &mut output.projects
        } else {
            &mut output.unity
        };
        ensure!(records.len() < MAX_RECORDS, "too many database records");
        let mut data = Vec::new();
        let mut next = Some(address);
        while let Some(address) = next {
            ensure!(
                consumed.insert(address),
                "duplicate database block reference"
            );
            let block = by_address.get(&address).context("missing database block")?;
            ensure!(
                block.collection == segment.collection,
                "database block crosses a collection boundary"
            );
            ensure!(
                block.data.len() <= MAX_DOCUMENT_BYTES.saturating_sub(data.len()),
                "database document exceeds its byte limit"
            );
            data.extend(block.data);
            next = block.next;
            if let Some(address) = next {
                ensure!(
                    by_address
                        .get(&address)
                        .is_some_and(|segment| segment.continuation),
                    "invalid continuation block"
                );
            }
        }
        let (entry, length) = document(&data, 0)?;
        ensure!(
            length == data.len(),
            "unexpected data after database document"
        );
        records.push(entry);
    }
    ensure!(
        by_address.len() == consumed.len(),
        "orphaned database block"
    );
    Ok(output)
}

/// Proves that the existing reader did not omit any persistent source records.
/// A successful migration is a separate prerequisite before the caller may clean this file.
/// This source module is also compiled by the importer bin, which does not clean data.
#[allow(dead_code)]
pub fn fully_understood_for_cleanup(bytes: &[u8]) -> Result<bool> {
    let parsed = read(bytes)?;
    let header = bytes.get(..PAGE_SIZE).context("missing database header")?;
    let (collections, _) = document(&header[COLLECTIONS_OFFSET..], 0)?;
    if collections
        .keys()
        .any(|name| !matches!(name.as_str(), "projects" | "unityVersions"))
    {
        return Ok(false);
    }
    let known: BTreeSet<usize> = ["projects", "unityVersions"]
        .into_iter()
        .map(|name| collection_id(&collections, name, bytes))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();
    let last = u32_at(header, 64)? as usize;
    for (index, page) in bytes.chunks_exact(PAGE_SIZE).enumerate().skip(1) {
        if index > last {
            // LiteDB may reserve trailing pages, but this reader did not inspect them.
            if page.iter().any(|byte| *byte != 0) {
                return Ok(false);
            }
            continue;
        }
        if page[4] != 4 {
            if !matches!(page[4], 2 | 3) {
                return Ok(false);
            }
            continue;
        }
        let highest = usize::from(page[30]);
        let has_slot = (0..=highest).any(|slot| {
            let offset = PAGE_SIZE - 4 * (slot + 1);
            page.get(offset + 2..offset + 4)
                .is_some_and(|start| start != [0, 0])
        });
        if page[23] == 0 {
            let footer = PAGE_SIZE - 4 * (highest + 1);
            if has_slot || page[PAGE_HEADER..footer].iter().any(|byte| *byte != 0) {
                return Ok(false);
            }
            continue;
        }
        if !known.contains(&(u32_at(page, 19)? as usize)) {
            return Ok(false);
        }
    }
    for project in &parsed.projects {
        if !known_document(
            project,
            &[
                "Path",
                "UnityVersion",
                "Favorite",
                "CreatedAt",
                "LastModified",
                "vrc-get",
            ],
        ) {
            return Ok(false);
        }
        if let Some(details) = project.get("vrc-get") {
            let Some(details) = details.as_object() else {
                return Ok(false);
            };
            if !known_document(
                details,
                &[
                    "cached_unity_version",
                    "unity_revision",
                    "unity_path",
                    "custom_unity_args",
                ],
            ) {
                return Ok(false);
            }
        }
    }
    if parsed
        .unity
        .iter()
        .any(|item| !known_document(item, &["Path", "Version", "LoadedFromHub"]))
    {
        return Ok(false);
    }
    Ok(true)
}

#[allow(dead_code)]
fn known_document(document: &Document, allowed: &[&str]) -> bool {
    document
        .iter()
        .all(|(key, value)| allowed.contains(&key.as_str()) && !contains_ambiguous_null(value))
}

#[allow(dead_code)]
fn contains_ambiguous_null(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(items) => items.iter().any(contains_ambiguous_null),
        Value::Object(fields) => fields.values().any(contains_ambiguous_null),
        _ => false,
    }
}

fn collection_id(collections: &Document, name: &str, bytes: &[u8]) -> Result<Option<usize>> {
    let Some(value) = collections.get(name) else {
        return Ok(None);
    };
    let id = value
        .as_u64()
        .and_then(|id| usize::try_from(id).ok())
        .context("invalid collection reference")?;
    let offset = id
        .checked_mul(PAGE_SIZE)
        .context("invalid collection page")?;
    let page = bytes.get(offset..).context("missing collection page")?;
    ensure!(
        page.get(4) == Some(&2) && u32_at(page, 0)? as usize == id,
        "invalid collection page"
    );
    Ok(Some(id))
}

fn collect_segments<'file>(
    page_id: usize,
    page: &'file [u8],
    collection: usize,
    output: &mut BTreeMap<Address, Segment<'file>>,
) -> Result<()> {
    let highest = page[30];
    ensure!(highest != u8::MAX, "missing database slot table");
    let footer = PAGE_SIZE - 4 * (usize::from(highest) + 1);
    let mut occupied = Vec::with_capacity(usize::from(page[23]));
    for slot in 0..=highest {
        let footer_offset = PAGE_SIZE - 4 * (usize::from(slot) + 1);
        let len = usize::from(u16_at(page, footer_offset)?);
        let start = usize::from(u16_at(page, footer_offset + 2)?);
        if start == 0 {
            ensure!(len == 0, "unused database slot has a length");
            continue;
        }
        let end = start + len;
        ensure!(
            start >= PAGE_HEADER && end <= footer && len > BLOCK_HEADER,
            "invalid database slot bounds"
        );
        occupied.push((start, end));
        let block = &page[start..end];
        ensure!(block[0] <= 1, "invalid database block type");
        let next_page = u32_at(block, 1)?;
        let next_slot = block[5];
        let next = match (next_page, next_slot) {
            (u32::MAX, u8::MAX) => None,
            (u32::MAX, _) | (_, u8::MAX) => anyhow::bail!("invalid database block address"),
            (page, slot) => Some(Address {
                page: page as usize,
                slot,
            }),
        };
        output.insert(
            Address {
                page: page_id,
                slot,
            },
            Segment {
                collection,
                continuation: block[0] == 1,
                next,
                data: &block[BLOCK_HEADER..],
            },
        );
    }
    occupied.sort_unstable();
    ensure!(
        occupied.len() == usize::from(page[23])
            && occupied.windows(2).all(|pair| pair[0].1 <= pair[1].0),
        "inconsistent database slot table"
    );
    Ok(())
}

fn document(bytes: &[u8], depth: usize) -> Result<(Document, usize)> {
    ensure!(
        depth < MAX_DEPTH,
        "database document exceeds its nesting limit"
    );
    let len = u32_at(bytes, 0)? as usize;
    ensure!(
        (5..=MAX_DOCUMENT_BYTES).contains(&len),
        "invalid database document length"
    );
    let (terminator, elements) = bytes
        .get(4..len)
        .and_then(<[u8]>::split_last)
        .context("truncated database document")?;
    ensure!(*terminator == 0, "missing database document terminator");
    let mut cursor = elements;
    let mut data = Map::new();
    while let Some((&kind, rest)) = cursor.split_first() {
        cursor = rest;
        let name = cstring(&mut cursor)?;
        let item = element(kind, &mut cursor, depth)?;
        ensure!(
            data.insert(name.to_owned(), item).is_none(),
            "duplicate database field"
        );
    }
    Ok((data, len))
}

fn element(kind: u8, bytes: &mut &[u8], depth: usize) -> Result<Value> {
    Ok(match kind {
        0x01 => Number::from_f64(f64::from_le_bytes(take(bytes, 8)?.try_into()?))
            .map_or(Value::Null, Value::Number),
        0x02 => {
            let len = u32::from_le_bytes(take(bytes, 4)?.try_into()?) as usize;
            let (terminator, contents) = take(bytes, len)?
                .split_last()
                .context("empty BSON string")?;
            ensure!(*terminator == 0, "invalid BSON string terminator");
            Value::String(std::str::from_utf8(contents)?.to_owned())
        }
        0x03 | 0x04 => {
            let (items, consumed) = document(bytes, depth + 1)?;
            let _ = take(bytes, consumed)?;
            if kind == 0x03 {
                Value::Object(items)
            } else {
                Value::Array(
                    (0..items.len())
                        .map(|index| {
                            items
                                .get(&index.to_string())
                                .cloned()
                                .context("invalid BSON array order")
                        })
                        .collect::<Result<Vec<_>>>()?,
                )
            }
        }
        0x05 => {
            let len = u32::from_le_bytes(take(bytes, 4)?.try_into()?) as usize;
            let _ = take(
                bytes,
                len.checked_add(1).context("invalid binary field length")?,
            )?;
            Value::Null
        }
        0x07 => {
            let _ = take(bytes, 12)?;
            Value::Null
        }
        0x08 => match take(bytes, 1)?[0] {
            0 => Value::Bool(false),
            1 => Value::Bool(true),
            _ => anyhow::bail!("invalid BSON boolean"),
        },
        0x09 | 0x12 => Value::from(i64::from_le_bytes(take(bytes, 8)?.try_into()?)),
        0x0A | 0x7F | 0xFF => Value::Null,
        0x10 => Value::from(i32::from_le_bytes(take(bytes, 4)?.try_into()?)),
        0x13 => {
            let _ = take(bytes, 16)?;
            Value::Null
        }
        _ => anyhow::bail!("unrecognized BSON field type"),
    })
}

fn cstring<'a>(bytes: &mut &'a [u8]) -> Result<&'a str> {
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .context("missing BSON field terminator")?;
    let name = std::str::from_utf8(take(bytes, end + 1)?.split_last().context("BSON field")?.1)?;
    Ok(name)
}

fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let (value, rest) = bytes
        .split_at_checked(len)
        .context("truncated BSON field")?;
    *bytes = rest;
    Ok(value)
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(offset..offset + 4)
            .context("truncated database header")?
            .try_into()?,
    ))
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        bytes
            .get(offset..offset + 2)
            .context("truncated database header")?
            .try_into()?,
    ))
}

#[cfg(test)]
mod cleanup_tests {
    use super::{PAGE_SIZE, fully_understood_for_cleanup};

    fn text(value: &str) -> Vec<u8> {
        let mut bytes = ((value.len() + 1) as u32).to_le_bytes().to_vec();
        bytes.extend(value.as_bytes());
        bytes.push(0);
        bytes
    }

    fn bson(items: &[(u8, &str, Vec<u8>)]) -> Vec<u8> {
        let mut bytes = vec![0; 4];
        for (kind, name, value) in items {
            bytes.push(*kind);
            bytes.extend(name.as_bytes());
            bytes.push(0);
            bytes.extend(value);
        }
        bytes.push(0);
        let len = bytes.len() as u32;
        bytes[..4].copy_from_slice(&len.to_le_bytes());
        bytes
    }

    fn document_page(page: &mut [u8], collection: u32, document: &[u8]) {
        page[4] = 4;
        page[19..23].copy_from_slice(&collection.to_le_bytes());
        page[23] = 1;
        page[33..38].fill(u8::MAX);
        page[38..38 + document.len()].copy_from_slice(document);
        page[PAGE_SIZE - 4..PAGE_SIZE - 2]
            .copy_from_slice(&((6 + document.len()) as u16).to_le_bytes());
        page[PAGE_SIZE - 2..].copy_from_slice(&32_u16.to_le_bytes());
    }

    fn fixture(project: Vec<u8>, extra_collection: bool) -> Vec<u8> {
        let mut bytes = vec![0; PAGE_SIZE * 3];
        let header = &mut bytes[..PAGE_SIZE];
        header[4] = 1;
        header[32..59].copy_from_slice(b"** This is a LiteDB file **");
        header[59] = 8;
        header[64..68].copy_from_slice(&2_u32.to_le_bytes());
        let mut collections = vec![(0x10, "projects", 1_u32.to_le_bytes().to_vec())];
        if extra_collection {
            collections.push((0x10, "other", 1_u32.to_le_bytes().to_vec()));
        }
        let map = bson(&collections);
        header[192..192 + map.len()].copy_from_slice(&map);
        let collection = &mut bytes[PAGE_SIZE..PAGE_SIZE * 2];
        collection[..4].copy_from_slice(&1_u32.to_le_bytes());
        collection[4] = 2;
        let page = &mut bytes[PAGE_SIZE * 2..];
        page[..4].copy_from_slice(&2_u32.to_le_bytes());
        document_page(page, 1, &project);
        bytes
    }

    #[test]
    fn cleanup_requires_only_read_collections_and_fields() -> anyhow::Result<()> {
        let known = bson(&[(0x02, "Path", text("C:\\fixture"))]);
        assert!(fully_understood_for_cleanup(&fixture(
            known.clone(),
            false
        ))?);
        assert!(!fully_understood_for_cleanup(&fixture(known, true))?);
        let unknown = bson(&[
            (0x02, "Path", text("C:\\fixture")),
            (0x02, "Unmapped", text("keep")),
        ]);
        assert!(!fully_understood_for_cleanup(&fixture(unknown, false))?);
        let nested = bson(&[(0x02, "unmapped", text("keep"))]);
        let unknown_nested = bson(&[
            (0x02, "Path", text("C:\\fixture")),
            (0x03, "vrc-get", nested),
        ]);
        assert!(!fully_understood_for_cleanup(&fixture(
            unknown_nested,
            false
        ))?);
        Ok(())
    }

    #[test]
    fn cleanup_rejects_data_pages_the_reader_skips() -> anyhow::Result<()> {
        let known = bson(&[(0x02, "Path", text("C:\\fixture"))]);
        let mut bytes = fixture(known.clone(), false);
        bytes[..PAGE_SIZE][64..68].copy_from_slice(&3_u32.to_le_bytes());
        bytes.extend(vec![0; PAGE_SIZE]);
        let page = &mut bytes[PAGE_SIZE * 3..];
        page[..4].copy_from_slice(&3_u32.to_le_bytes());
        document_page(page, 99, &known);
        assert!(!fully_understood_for_cleanup(&bytes)?);
        Ok(())
    }
}
