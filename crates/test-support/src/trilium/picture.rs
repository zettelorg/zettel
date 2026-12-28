//! What an import has made, in lines that do not depend on ids: two imports of the same export have the same.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use sqlx::FromRow;
use sqlx::types::Uuid;
use zettel_api::{Block, PageId};
use zettel_doc::blocks::read;
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, Stored};
use zettel_doc::schema::engine_config;

use crate::TestDb;

/// The page `$1` and all below it, as the tree shows them.
const PAGES: &str = "
    WITH RECURSIVE below AS (
      SELECT id, 0 AS depth, ARRAY['' COLLATE \"C\"] AS place FROM pages WHERE id = $1
      UNION ALL
      SELECT p.id, b.depth + 1, b.place || p.position
        FROM below b JOIN pages p ON p.parent_id = b.id
    )
    SELECT p.id, b.depth, p.title, coalesce(n.source_id, CASE b.depth WHEN 0 THEN 'the root' ELSE 'the rest' END) AS source_id,
           coalesce(n.state, 'made') AS state, coalesce(n.warnings, '[]')::text AS warnings,
           d.snapshot, j.blocks::text AS blocks,
           ARRAY(SELECT o.name FROM property_values v JOIN property_options o ON o.id = v.option_id
                  WHERE v.page_id = p.id ORDER BY o.name) AS tags,
           ARRAY(SELECT target_page_id FROM page_link l WHERE l.source_page_id = p.id) AS links
      FROM below b JOIN pages p ON p.id = b.id
      LEFT JOIN import_items n ON n.page_id = p.id AND n.state IN ('imported', 'failed')
      LEFT JOIN page_doc d ON d.page_id = p.id
      LEFT JOIN page_projection j ON j.page_id = p.id
     ORDER BY b.place";

/// The files of these pages, with a sum of what is stored of each.
const FILES: &str = "
    SELECT f.id, f.page_id, f.name, b.media_type, b.size_bytes,
           (SELECT md5(string_agg(c.data, ''::bytea ORDER BY c.seq)) FROM blob_chunks c
             WHERE c.blob_id = b.id) AS sum
      FROM files f JOIN blobs b ON b.id = f.blob_id AND b.state = 'ready' WHERE f.page_id = ANY($1)";

#[derive(FromRow)]
struct PageRow {
    id: Uuid,
    depth: i32,
    title: String,
    source_id: String,
    state: String,
    warnings: String,
    snapshot: Option<Vec<u8>>,
    blocks: Option<String>,
    tags: Vec<String>,
    links: Vec<Uuid>,
}

#[derive(FromRow)]
struct FileRow {
    id: Uuid,
    page_id: Uuid,
    name: String,
    media_type: String,
    size_bytes: i64,
    sum: Option<String>,
}

/// What everything is called, by its id.
type Names = BTreeMap<String, String>;

/// A block on one line, with names instead of ids.
fn line(block: &Block, names: &Names) -> Result<String> {
    let mut said = serde_json::to_value(&block.content)?;
    let kind = said["type"].take();
    let fields = said.as_object_mut().context("no block")?;
    fields.remove("type");
    fields.retain(|_, value| !value.is_null());
    let kind = kind.as_str().context("a block without a type")?;
    let mut line = format!(
        "{}{kind} {}",
        "  ".repeat(block.indent.get().into()),
        sorted(Value::Object(fields.clone()))
    );
    for (id, name) in names {
        line = line.replace(id, name);
    }
    Ok(line)
}

/// With the keys of every object in order. A `Value` keeps the order in which it was filled whenever something that
/// is built along turns on `preserve_order` of serde_json, and that depends on what else is built.
fn sorted(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            let fields: BTreeMap<String, Value> = fields.into_iter().collect();
            let fields = fields.into_iter().map(|(key, value)| (key, sorted(value)));
            Value::Object(fields.collect())
        }
        Value::Array(list) => Value::Array(list.into_iter().map(sorted).collect()),
        plain @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => plain,
    }
}

/// Fails unless somebody who opens the page finds what search and everybody else is told.
fn check_document(page: &PageRow) -> Result<Vec<Block>> {
    let blocks: Vec<Block> =
        serde_json::from_str(page.blocks.as_deref().context("no projection")?)?;
    let stored = Stored {
        snapshot: Some(page.snapshot.as_deref().context("no document")?),
        log: Vec::new(),
    };
    let document = OctoEngine::load(ClientId::random(), &stored, engine_config())?;
    ensure!(
        read(&document.tree()?) == blocks,
        "{} is another in its document",
        page.title
    );
    Ok(blocks)
}

/// Everything below the page `root` of an import, which is at rest: the tree in its order, and for each page its
/// blocks, files, tags, links and warnings.
///
/// # Errors
///
/// Fails if a page has another content in its document than in what was made from it.
pub async fn picture(db: &TestDb, root: PageId) -> Result<Vec<String>> {
    let pages: Vec<PageRow> = sqlx::query_as(PAGES)
        .bind(root.0)
        .fetch_all(db.pool())
        .await?;
    let ids: Vec<Uuid> = pages.iter().map(|page| page.id).collect();
    let files: Vec<FileRow> = sqlx::query_as(FILES)
        .bind(&ids)
        .fetch_all(db.pool())
        .await?;
    let mut names = Names::new();
    names.extend(
        pages
            .iter()
            .map(|page| (page.id.to_string(), format!("<{}>", page.source_id))),
    );
    names.extend(
        files
            .iter()
            .map(|file| (file.id.to_string(), format!("<{}>", file.name))),
    );
    let mut lines = Vec::new();
    for page in &pages {
        let indent = "    ".repeat(usize::try_from(page.depth)?);
        lines.push(format!(
            "{indent}# {:?} {} {}",
            page.title, page.source_id, page.state
        ));
        let mut add = |what: String| lines.push(format!("{indent}  {what}"));
        if page.source_id != "the root" {
            for block in check_document(page)? {
                add(line(&block, &names)?);
            }
        }
        let own = files.iter().filter(|file| file.page_id == page.id);
        let mut own: Vec<String> = own
            .map(|file| {
                let sum = file.sum.as_deref().unwrap_or("nothing");
                format!(
                    "- file {:?} {} {} {sum}",
                    file.name, file.media_type, file.size_bytes
                )
            })
            .collect();
        own.sort();
        own.extend(page.tags.iter().map(|tag| format!("- tag {tag:?}")));
        let mut links: Vec<_> = page
            .links
            .iter()
            .map(|to| names.get(&to.to_string()))
            .collect();
        links.sort();
        own.extend(
            links
                .iter()
                .map(|to| format!("- names {}", to.map_or("another page", |it| it))),
        );
        if page.warnings != "[]" {
            own.push(format!("- warned {}", page.warnings));
        }
        own.into_iter().for_each(&mut add);
    }
    Ok(lines)
}
