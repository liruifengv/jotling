use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use chrono::{Datelike as _, Local, TimeZone as _, Utc};
use fuzzy_matcher::FuzzyMatcher as _;
use fuzzy_matcher::skim::SkimMatcherV2;
use markdown::mdast::Node;
use markdown::{Options, ParseOptions};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::i18n::LanguagePref;

pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "avif", "bmp"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearancePref {
    #[default]
    System,
    Light,
    Dark,
}

fn default_auto_check_updates() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub always_on_top: bool,
    pub show_menu_bar: bool,
    pub escape_loses_focus: bool,
    pub format_bar_visible: bool,
    pub zoom_percent: u32,
    pub appearance: AppearancePref,
    pub language: LanguagePref,
    #[serde(default)]
    pub settings_scroll_y: f32,
    pub toggle_hotkey: String,
    pub create_hotkey: String,
    pub search_hotkey: String,
    pub capture_hotkey: String,
    pub double_shift_capture: bool,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub last_update_check_at: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            always_on_top: true,
            show_menu_bar: true,
            escape_loses_focus: false,
            format_bar_visible: false,
            zoom_percent: 100,
            appearance: AppearancePref::System,
            language: LanguagePref::System,
            settings_scroll_y: 0.0,
            toggle_hotkey: "alt+space".into(),
            create_hotkey: "alt+shift+n".into(),
            search_hotkey: "alt+p".into(),
            capture_hotkey: "alt+shift+c".into(),
            double_shift_capture: false,
            auto_check_updates: true,
            last_update_check_at: 0,
        }
    }
}

fn default_revision() -> u64 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NoteMeta {
    pub id: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_opened_at: i64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub pin_order: Option<u8>,
    #[serde(default)]
    pub scroll_y: f32,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<String>,
    #[serde(default = "default_revision")]
    pub revision: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrashMeta {
    pub id: String,
    pub title: String,
    pub deleted_at: i64,
    #[serde(default)]
    pub was_pinned: bool,
    #[serde(default)]
    pub scroll_y: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Metadata {
    pub notes: Vec<NoteMeta>,
    pub trash: Vec<TrashMeta>,
    pub current_note_id: Option<String>,
    pub settings: Settings,
}

#[derive(Clone, Debug)]
pub struct NoteSummary {
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub pinned: bool,
    pub pin_order: Option<u8>,
    pub is_trash: bool,
}

#[derive(Clone, Debug)]
struct CachedNote {
    markdown: String,
    plain: String,
    dirty: bool,
}

impl CachedNote {
    fn from_markdown(markdown: String) -> Self {
        let doc = extract_doc_info(&markdown);
        Self {
            markdown,
            plain: doc.plain,
            dirty: false,
        }
    }
}

pub struct DocInfo {
    pub title: String,
    pub plain: String,
    pub snippet: String,
}

fn collect_text(node: &Node, out: &mut String) {
    match node {
        Node::Text(t) => out.push_str(&t.value),
        Node::InlineCode(c) => out.push_str(&c.value),
        Node::Code(c) => out.push_str(&c.value),
        Node::Image(img) => out.push_str(&img.alt),
        Node::Break(_) => out.push(' '),
        _ => {
            if let Some(children) = node.children() {
                for child in children {
                    collect_text(child, out);
                    if matches!(
                        child,
                        Node::Paragraph(_)
                            | Node::Heading(_)
                            | Node::ListItem(_)
                            | Node::Code(_)
                            | Node::Blockquote(_)
                            | Node::TableRow(_)
                    ) {
                        out.push('\n');
                    }
                }
            }
        }
    }
}

pub fn extract_doc_info(markdown: &str) -> DocInfo {
    let mut plain = String::new();
    let mut title = String::new();
    if let Ok(Node::Root(root)) = markdown::to_mdast(markdown, &ParseOptions::gfm()) {
        for child in &root.children {
            let mut block_text = String::new();
            collect_text(child, &mut block_text);
            let trimmed = block_text.trim();
            if title.is_empty() && !trimmed.is_empty() {
                title = trimmed.lines().next().unwrap_or("").trim().to_string();
            }
            if !trimmed.is_empty() {
                if !plain.is_empty() {
                    plain.push('\n');
                }
                plain.push_str(trimmed);
            }
        }
    } else {
        plain = markdown.to_string();
        title = markdown
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim_start_matches('#')
            .trim()
            .to_string();
    }

    if title.is_empty() {
        title = "New Note".into();
    }
    if title.chars().count() > 80 {
        title = title.chars().take(80).collect();
    }

    let rest = plain
        .strip_prefix(&title)
        .map(str::trim_start)
        .unwrap_or(plain.as_str());
    let snippet = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    let snippet = if snippet.is_empty() {
        "No additional text".into()
    } else {
        snippet.chars().take(140).collect()
    };

    DocInfo {
        title,
        plain,
        snippet,
    }
}

pub fn relative_time(ts: i64, prefix: &str) -> String {
    let now = Utc::now().timestamp();
    let diff = (now - ts).max(0);
    if diff < 45 {
        return format!("{prefix}just now");
    }
    if diff < 3600 {
        let m = diff / 60;
        return format!("{prefix}{m}m ago");
    }
    let Some(dt) = Local.timestamp_opt(ts, 0).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let date = dt.date_naive();
    if date == today {
        return format!("{prefix}{}", dt.format("%H:%M"));
    }
    if (today - date).num_days() == 1 {
        return format!("{prefix}Yesterday");
    }
    if (today - date).num_days() < 7 {
        return format!("{prefix}{}d ago", (today - date).num_days());
    }
    if date.year() == today.year() {
        format!("{prefix}{}", dt.format("%b %d"))
    } else {
        format!("{prefix}{}", dt.format("%b %d, %Y"))
    }
}

pub fn full_date(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

pub struct NoteStore {
    root: PathBuf,
    pub meta: Metadata,
    cache: HashMap<String, CachedNote>,
    trash_cache: HashMap<String, CachedNote>,
}

impl NoteStore {
    pub fn default_root() -> PathBuf {
        if let Ok(dir) = std::env::var("JOTLING_DIR") {
            return PathBuf::from(dir);
        }
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("jotling")
    }

    pub fn open(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(root.join("notes/assets"))?;
        fs::create_dir_all(root.join("trash/assets"))?;
        let meta_path = root.join("metadata.json");
        let mut meta: Metadata = if meta_path.exists() {
            let raw = fs::read_to_string(&meta_path)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            Metadata::default()
        };

        let mut changed = false;
        for entry in fs::read_dir(root.join("notes"))? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("md") {
                let id = path.file_stem().unwrap().to_string_lossy().to_string();
                if !meta.notes.iter().any(|n| n.id == id) {
                    let mtime = entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or_else(|| Utc::now().timestamp());
                    meta.notes.push(NoteMeta {
                        id,
                        created_at: mtime,
                        updated_at: mtime,
                        last_opened_at: mtime,
                        pinned: false,
                        pin_order: None,
                        scroll_y: 0.0,
                        source: None,
                        idempotency_key: None,
                        revision: 1,
                    });
                    changed = true;
                }
            }
        }
        meta.notes
            .retain(|n| root.join("notes").join(format!("{}.md", n.id)).exists());
        meta.trash
            .retain(|n| root.join("trash").join(format!("{}.md", n.id)).exists());

        if meta
            .current_note_id
            .as_ref()
            .is_some_and(|id| !meta.notes.iter().any(|n| &n.id == id))
        {
            meta.current_note_id = None;
            changed = true;
        }

        let mut store = Self {
            root,
            meta,
            cache: HashMap::new(),
            trash_cache: HashMap::new(),
        };
        if store.meta.notes.is_empty() {
            let id = store.create_note()?;
            store.meta.current_note_id = Some(id);
            store.save_metadata()?;
        } else if changed {
            store.save_metadata()?;
        }
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn note_file_path(&self, id: &str) -> PathBuf {
        self.note_path(id, false)
    }

    pub fn meta_for(&self, id: &str) -> Option<&NoteMeta> {
        self.meta.notes.iter().find(|n| n.id == id)
    }

    pub fn create_protocol_note(
        &mut self,
        markdown: &str,
        source: Option<String>,
        key: Option<String>,
        pinned: bool,
    ) -> Result<(String, bool)> {
        if let Some(ref k) = key
            && let Some(existing) = self
                .meta
                .notes
                .iter()
                .find(|n| n.idempotency_key.as_ref() == Some(k))
        {
            return Ok((existing.id.clone(), false));
        }
        let prev_current = self.meta.current_note_id.clone();
        let id = self.create_note()?;
        self.meta.current_note_id = prev_current;
        if let Some(meta) = self.meta.notes.iter_mut().find(|n| n.id == id) {
            meta.source = source;
            meta.idempotency_key = key;
        }
        if !markdown.is_empty() {
            self.save_note(&id, markdown)?;
            if let Some(meta) = self.meta.notes.iter_mut().find(|n| n.id == id) {
                meta.revision = 1;
            }
        }
        if pinned && !self.is_pinned(&id) {
            self.toggle_pin(&id)?;
        }
        self.flush()?;
        Ok((id, true))
    }

    pub fn replace_protocol_note(&mut self, id: &str, markdown: &str) -> Result<u64> {
        self.save_note(id, markdown)?;
        self.flush()?;
        Ok(self.meta_for(id).map(|m| m.revision).unwrap_or(1))
    }

    pub fn set_root(&mut self, new_root: PathBuf) -> Result<()> {
        let other = NoteStore::open(new_root)?;
        *self = other;
        Ok(())
    }

    fn save_metadata(&self) -> Result<()> {
        let raw = serde_json::to_string_pretty(&self.meta)?;
        atomic_write(&self.root.join("metadata.json"), raw.as_bytes())
    }

    fn note_path(&self, id: &str, trash: bool) -> PathBuf {
        let base = if trash { "trash" } else { "notes" };
        self.root.join(base).join(format!("{id}.md"))
    }

    pub fn load_note(&mut self, id: &str) -> Result<String> {
        if !self.cache.contains_key(id) {
            let path = self.note_path(id, false);
            let md =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            self.cache
                .insert(id.to_string(), CachedNote::from_markdown(md));
        }
        Ok(self.cache[id].markdown.clone())
    }

    pub fn load_trash_note(&mut self, id: &str) -> Result<String> {
        if !self.trash_cache.contains_key(id) {
            let path = self.note_path(id, true);
            let md =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            self.trash_cache
                .insert(id.to_string(), CachedNote::from_markdown(md));
        }
        Ok(self.trash_cache[id].markdown.clone())
    }

    pub fn create_note(&mut self) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        fs::write(self.note_path(&id, false), "")?;
        self.meta.notes.push(NoteMeta {
            id: id.clone(),
            created_at: now,
            updated_at: now,
            last_opened_at: now,
            pinned: false,
            pin_order: None,
            scroll_y: 0.0,
            source: None,
            idempotency_key: None,
            revision: 1,
        });
        self.cache
            .insert(id.clone(), CachedNote::from_markdown(String::new()));
        self.meta.current_note_id = Some(id.clone());
        self.save_metadata()?;
        Ok(id)
    }

    pub fn duplicate_note(&mut self, id: &str) -> Result<String> {
        let md = self.load_note(id)?;
        let new_id = self.create_note()?;
        self.save_note(&new_id, &md)?;
        Ok(new_id)
    }

    pub fn open_note(&mut self, id: &str, trash: bool) -> Result<String> {
        let md = if trash {
            self.load_trash_note(id)?
        } else {
            let md = self.load_note(id)?;
            let now = Utc::now().timestamp();
            if let Some(meta) = self.meta.notes.iter_mut().find(|n| n.id == id) {
                meta.last_opened_at = now;
            }
            self.meta.current_note_id = Some(id.to_string());
            self.save_metadata()?;
            md
        };
        Ok(md)
    }

    pub fn save_note(&mut self, id: &str, markdown: &str) -> Result<bool> {
        let should_write = match self.cache.get(id) {
            Some(c) => c.markdown != markdown,
            None => {
                let existing = fs::read_to_string(self.note_path(id, false)).unwrap_or_default();
                existing != markdown
            }
        };
        let mut cached = CachedNote::from_markdown(markdown.to_string());
        cached.dirty = true;
        self.cache.insert(id.to_string(), cached);
        if should_write && let Some(meta) = self.meta.notes.iter_mut().find(|n| n.id == id) {
            meta.updated_at = Utc::now().timestamp();
            meta.revision += 1;
        }
        Ok(should_write)
    }

    pub fn flush(&mut self) -> Result<()> {
        let dirty_ids: Vec<String> = self
            .cache
            .iter()
            .filter(|(_, c)| c.dirty)
            .map(|(id, _)| id.clone())
            .collect();
        for id in dirty_ids {
            let path = self.note_path(&id, false);
            if let Some(c) = self.cache.get_mut(&id) {
                atomic_write(&path, c.markdown.as_bytes())?;
                c.dirty = false;
            }
        }
        self.save_metadata()
    }

    pub fn toggle_pin(&mut self, id: &str) -> Result<bool> {
        let Some(ix) = self.meta.notes.iter().position(|n| n.id == id) else {
            return Ok(false);
        };
        if self.meta.notes[ix].pinned {
            let old_order = self.meta.notes[ix].pin_order;
            self.meta.notes[ix].pinned = false;
            self.meta.notes[ix].pin_order = None;
            if let Some(old) = old_order {
                for n in &mut self.meta.notes {
                    if let Some(o) = n.pin_order
                        && o > old
                    {
                        n.pin_order = Some(o - 1);
                    }
                }
            }
            self.save_metadata()?;
            return Ok(false);
        }
        let next = (1..=9)
            .find(|d| !self.meta.notes.iter().any(|n| n.pin_order == Some(*d)))
            .unwrap_or_else(|| {
                self.meta
                    .notes
                    .iter()
                    .filter_map(|n| n.pin_order)
                    .max()
                    .unwrap_or(0)
                    + 1
            });
        self.meta.notes[ix].pinned = true;
        self.meta.notes[ix].pin_order = Some(next);
        self.save_metadata()?;
        Ok(true)
    }

    pub fn note_for_digit(&self, digit: u8) -> Option<String> {
        self.meta
            .notes
            .iter()
            .find(|n| n.pinned && n.pin_order == Some(digit))
            .map(|n| n.id.clone())
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.meta.notes.iter().any(|n| n.id == id && n.pinned)
    }

    pub fn pin_order(&self, id: &str) -> Option<u8> {
        self.meta
            .notes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| n.pin_order)
    }

    pub fn is_trash(&self, id: &str) -> bool {
        self.meta.trash.iter().any(|n| n.id == id)
    }

    pub fn delete_note(&mut self, id: &str) -> Result<()> {
        let Some(ix) = self.meta.notes.iter().position(|n| n.id == id) else {
            bail!("note not found");
        };
        self.flush()?;
        let was_pinned = self.meta.notes[ix].pinned;
        if was_pinned {
            self.toggle_pin(id)?;
        }
        let ix = self.meta.notes.iter().position(|n| n.id == id).unwrap();
        self.meta.notes.remove(ix);
        let md = self.load_note(id)?;
        let title = extract_doc_info(&md).title;
        fs::rename(self.note_path(id, false), self.note_path(id, true))?;
        let assets_src = self.root.join("notes/assets").join(id);
        let assets_dst = self.root.join("trash/assets").join(id);
        if assets_src.exists() {
            let _ = fs::rename(&assets_src, &assets_dst);
        }
        self.cache.remove(id);
        self.trash_cache
            .insert(id.to_string(), CachedNote::from_markdown(md));
        self.meta.trash.push(TrashMeta {
            id: id.to_string(),
            title,
            deleted_at: Utc::now().timestamp(),
            was_pinned,
            scroll_y: 0.0,
        });
        if self.meta.current_note_id.as_deref() == Some(id) {
            self.meta.current_note_id = self
                .most_recent_note_id()
                .or_else(|| self.create_note().ok());
        }
        self.save_metadata()?;
        Ok(())
    }

    pub fn delete_all_notes(&mut self) -> Result<usize> {
        self.flush()?;
        let ids: Vec<String> = self.meta.notes.iter().map(|n| n.id.clone()).collect();
        let count = ids.len();
        for id in ids {
            self.delete_note(&id)?;
        }
        Ok(count)
    }

    pub fn restore_note(&mut self, id: &str) -> Result<()> {
        let Some(ix) = self.meta.trash.iter().position(|n| n.id == id) else {
            bail!("trashed note not found");
        };
        let trash = self.meta.trash.remove(ix);
        let md = self.load_trash_note(id)?;
        fs::rename(self.note_path(id, true), self.note_path(id, false))?;
        let assets_src = self.root.join("trash/assets").join(id);
        let assets_dst = self.root.join("notes/assets").join(id);
        if assets_src.exists() {
            let _ = fs::rename(&assets_src, &assets_dst);
        }
        let now = Utc::now().timestamp();
        let stat = fs::metadata(self.note_path(id, false)).ok();
        let created = stat
            .and_then(|m| m.created().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(now);
        self.trash_cache.remove(id);
        self.cache
            .insert(id.to_string(), CachedNote::from_markdown(md));
        self.meta.notes.push(NoteMeta {
            id: id.to_string(),
            created_at: created,
            updated_at: now,
            last_opened_at: now,
            pinned: false,
            pin_order: None,
            scroll_y: trash.scroll_y,
            source: None,
            idempotency_key: None,
            revision: 1,
        });
        if trash.was_pinned {
            let _ = self.toggle_pin(id);
        }
        self.meta.current_note_id = Some(id.to_string());
        self.save_metadata()?;
        Ok(())
    }

    pub fn delete_permanently(&mut self, id: &str) -> Result<()> {
        let _ = fs::remove_file(self.note_path(id, true));
        let _ = fs::remove_dir_all(self.root.join("trash/assets").join(id));
        self.meta.trash.retain(|n| n.id != id);
        self.trash_cache.remove(id);
        self.save_metadata()?;
        Ok(())
    }

    pub fn empty_trash(&mut self) -> Result<usize> {
        let count = self.meta.trash.len();
        for entry in self.meta.trash.clone() {
            self.delete_permanently(&entry.id)?;
        }
        Ok(count)
    }

    pub fn most_recent_note_id(&self) -> Option<String> {
        self.meta
            .notes
            .iter()
            .max_by_key(|n| n.last_opened_at)
            .map(|n| n.id.clone())
            .or_else(|| self.meta.notes.first().map(|n| n.id.clone()))
    }

    pub fn summary(&mut self, id: &str, trash: bool) -> Option<NoteSummary> {
        if trash {
            let meta = self.meta.trash.iter().find(|n| n.id == id)?.clone();
            let md = self.load_trash_note(id).ok()?;
            let info = extract_doc_info(&md);
            Some(NoteSummary {
                id: id.to_string(),
                title: info.title,
                snippet: info.snippet,
                updated_at: meta.deleted_at,
                deleted_at: Some(meta.deleted_at),
                pinned: false,
                pin_order: None,
                is_trash: true,
            })
        } else {
            let meta = self.meta.notes.iter().find(|n| n.id == id)?.clone();
            let md = self.load_note(id).ok()?;
            let info = extract_doc_info(&md);
            Some(NoteSummary {
                id: id.to_string(),
                title: info.title,
                snippet: info.snippet,
                updated_at: meta.updated_at,
                deleted_at: None,
                pinned: meta.pinned,
                pin_order: meta.pin_order,
                is_trash: false,
            })
        }
    }

    pub fn scroll_y(&self, id: &str, trash: bool) -> f32 {
        let y = if trash {
            self.meta
                .trash
                .iter()
                .find(|n| n.id == id)
                .map(|n| n.scroll_y)
        } else {
            self.meta
                .notes
                .iter()
                .find(|n| n.id == id)
                .map(|n| n.scroll_y)
        };
        y.unwrap_or(0.0)
    }

    pub fn set_scroll_y(&mut self, id: &str, trash: bool, y: f32) {
        let y = y.max(0.0);
        let slot = if trash {
            self.meta
                .trash
                .iter_mut()
                .find(|n| n.id == id)
                .map(|n| &mut n.scroll_y)
        } else {
            self.meta
                .notes
                .iter_mut()
                .find(|n| n.id == id)
                .map(|n| &mut n.scroll_y)
        };
        if let Some(slot) = slot {
            *slot = y;
        }
    }

    pub fn current_title(&mut self, id: &str, trash: bool) -> String {
        self.summary(id, trash)
            .map(|s| s.title)
            .unwrap_or_else(|| "New Note".into())
    }

    pub fn search(&mut self, query: &str, trash: bool) -> Vec<NoteSummary> {
        let ids: Vec<String> = if trash {
            self.meta.trash.iter().map(|n| n.id.clone()).collect()
        } else {
            self.meta.notes.iter().map(|n| n.id.clone()).collect()
        };
        let mut items: Vec<NoteSummary> = ids
            .iter()
            .filter_map(|id| self.summary(id, trash))
            .collect();

        let query = query.trim();
        if query.is_empty() {
            items.sort_by(|a, b| match (b.pinned, a.pinned) {
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (true, true) => a.pin_order.unwrap_or(99).cmp(&b.pin_order.unwrap_or(99)),
                _ => b.updated_at.cmp(&a.updated_at),
            });
            return items;
        }

        let matcher = SkimMatcherV2::default();
        let mut scored: Vec<(i64, NoteSummary)> = items
            .into_iter()
            .filter_map(|item| {
                let title_score = matcher.fuzzy_match(&item.title, query).map(|s| s * 3);
                let plain = if item.is_trash {
                    self.trash_cache.get(&item.id).map(|c| c.plain.clone())
                } else {
                    self.cache.get(&item.id).map(|c| c.plain.clone())
                }
                .unwrap_or_default();
                let body_score = matcher.fuzzy_match(&plain, query);
                let score = title_score.or(body_score)?;
                let boosted = score + if item.pinned { 50 } else { 0 };
                Some((boosted, item))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.updated_at.cmp(&a.1.updated_at)));
        scored.into_iter().map(|(_, item)| item).collect()
    }

    pub fn save_attachment(
        &self,
        note_id: &str,
        original_name: Option<&str>,
        bytes: &[u8],
    ) -> Result<String> {
        if bytes.len() as u64 > MAX_IMAGE_BYTES {
            bail!("Image exceeds the 20 MiB limit");
        }
        let ext = original_name
            .and_then(|n| Path::new(n).extension())
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| IMAGE_EXTENSIONS.contains(&e.as_str()))
            .unwrap_or_else(|| "png".into());
        let dir = self.root.join("notes/assets").join(note_id);
        fs::create_dir_all(&dir)?;
        let name = format!("{}.{ext}", Uuid::new_v4().simple());
        fs::write(dir.join(&name), bytes)?;
        Ok(format!("assets/{note_id}/{name}"))
    }

    pub fn import_image_file(&self, note_id: &str, src: &Path) -> Result<String> {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !IMAGE_EXTENSIONS.contains(&ext.as_str()) {
            bail!("Unsupported image type: {}", src.display());
        }
        let stat = fs::metadata(src)?;
        if stat.len() > MAX_IMAGE_BYTES {
            bail!("Image exceeds the 20 MiB limit: {}", src.display());
        }
        let bytes = fs::read(src)?;
        self.save_attachment(note_id, src.file_name().and_then(|n| n.to_str()), &bytes)
    }

    pub fn resolve_asset(&self, _note_id: &str, url: &str, trash: bool) -> Option<PathBuf> {
        let clean = url
            .trim_matches(['<', '>'])
            .split(' ')
            .next()
            .unwrap_or(url);
        if clean.starts_with("http://")
            || clean.starts_with("https://")
            || clean.starts_with("data:")
        {
            return None;
        }
        if let Some(rest) = clean.strip_prefix("file://") {
            return Some(PathBuf::from(rest));
        }
        let path = PathBuf::from(clean);
        if path.is_absolute() {
            return path.exists().then_some(path);
        }
        let base = if trash { "trash" } else { "notes" };
        let candidate = self.root.join(base).join(&path);
        if candidate.exists() {
            Some(candidate)
        } else {
            let fallback = self.root.join("notes").join(&path);
            fallback.exists().then_some(fallback)
        }
    }

    pub fn export_html(&mut self, id: &str) -> Result<String> {
        let md = self.load_note(id)?;
        let title = extract_doc_info(&md).title;
        let mut opts = Options::gfm();
        opts.compile.allow_dangerous_html = true;
        let body = markdown::to_html_with_options(&md, &opts).unwrap_or_default();
        Ok(format!(
            "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>{}</title>\n\
             <style>body{{font-family:-apple-system,BlinkMacSystemFont,sans-serif;max-width:720px;margin:40px auto;padding:0 20px;line-height:1.6;color:#1c1c1e}}\
             pre{{background:#f4f4f6;padding:12px;border-radius:8px;overflow-x:auto}}code{{font-family:ui-monospace,Menlo,monospace}}\
             blockquote{{border-left:3px solid #d0d0d5;margin-left:0;padding-left:16px;color:#555}}img{{max-width:100%}}\
             table{{border-collapse:collapse}}td,th{{border:1px solid #ddd;padding:6px 12px}}</style></head>\n<body>\n{body}\n</body></html>",
            html_escape(&title)
        ))
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    if let Err(err) = fs::rename(&tmp, path) {
        if cfg!(target_os = "windows") && path.exists() {
            fs::remove_file(path)?;
            fs::rename(&tmp, path)?;
        } else {
            return Err(err.into());
        }
    }
    Ok(())
}

pub struct StoreLock {
    path: PathBuf,
}

impl StoreLock {
    pub fn acquire(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let path = root.join(".lock");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    let _ = writeln!(file, "{}", std::process::id());
                    return Ok(Self { path });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age > std::time::Duration::from_secs(30));
                    if stale {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    if std::time::Instant::now() >= deadline {
                        bail!("store is locked by another process");
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                Err(err) => return Err(err.into()),
            }
        }
    }
}

impl Drop for StoreLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
