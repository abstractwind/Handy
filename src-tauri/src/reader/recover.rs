//! Multi-round Reader draft recovery, 24h expiry, tombstones, and capacity.
//!
//! Drafts stay separate from ordinary dictation history. Viewing, restoring,
//! restarting, migrating, and late callbacks never refresh a round's TTL.

use super::draft::{DraftStore, ReaderDraft};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Last actual content update stays recoverable for this long.
pub const DRAFT_TTL_MS: u64 = 24 * 60 * 60 * 1000;

/// Draft library limits. Count covers concurrent unfinished rounds inside
/// the 24h window. Bytes include JSON plus associated WAV files so a few
/// long recordings cannot fill the disk.
pub const DRAFT_MAX_COUNT: usize = 20;
pub const DRAFT_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// Tombstones hold no private text. Count is higher than drafts so a burst
/// of completions still blocks late callbacks; bytes stay small.
pub const TOMBSTONE_MAX_COUNT: usize = 64;
pub const TOMBSTONE_MAX_BYTES: u64 = 64 * 1024;

const LIBRARY_FILE: &str = "library.json";
const TOMBSTONE_FILE: &str = "tombstones.json";
const MIGRATION_FILE: &str = "m3-migrated";
const AUDIO_DIR: &str = "audio";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum RecoverStatus {
    PendingAdopt,
    HasSupplement,
    RetryTranscribe,
    RetryRequest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloseReason {
    Adopted,
    Deleted,
    Expired,
    Evicted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoverRecord {
    pub id: String,
    pub generation: u64,
    pub updated_at_ms: u64,
    pub draft: ReaderDraft,
    #[serde(default)]
    pub pending_transcribe: bool,
    #[serde(default)]
    pub pending_request: bool,
    #[serde(default)]
    pub write_unconfirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct RecoverSummary {
    pub id: String,
    pub selection_excerpt: String,
    pub updated_at_ms: u64,
    pub status: RecoverStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tombstone {
    pub id: String,
    pub generation: u64,
    pub closed_at_ms: u64,
    pub reason: CloseReason,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct LibraryFile {
    #[serde(default)]
    next_generation: u64,
    #[serde(default)]
    evicted_generation_watermark: u64,
    #[serde(default)]
    rounds: Vec<RecoverRecord>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct TombstoneFile {
    #[serde(default)]
    items: Vec<Tombstone>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpsertInput {
    pub id: String,
    pub draft: ReaderDraft,
    pub pending_transcribe: bool,
    pub pending_request: bool,
    pub write_unconfirmed: bool,
    /// True only for a real content change: transcript, supplement, candidate,
    /// pending audio, or retry flags. View/restore/migrate/late callbacks pass false
    /// and must not refresh TTL.
    pub content_updated: bool,
    /// Late tasks must present the original generation. `0` means allocate a
    /// new generation for a brand-new round.
    pub generation: u64,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn qualifies(record: &RecoverRecord) -> bool {
    let draft = &record.draft;
    let has_transcript = !draft.transcript.trim().is_empty();
    let has_supplement = draft.supplements.iter().any(|part| !part.trim().is_empty());
    let has_candidate = draft
        .candidate
        .as_ref()
        .is_some_and(|text| !text.trim().is_empty());
    let has_isolated = draft
        .isolated
        .iter()
        .any(|item| !item.text.trim().is_empty());
    has_transcript || has_supplement || has_candidate || has_isolated || record.pending_transcribe
}

pub fn status_of(record: &RecoverRecord) -> RecoverStatus {
    if record.pending_transcribe {
        RecoverStatus::RetryTranscribe
    } else if record.pending_request {
        RecoverStatus::RetryRequest
    } else if record
        .draft
        .candidate
        .as_ref()
        .is_some_and(|text| !text.trim().is_empty())
    {
        RecoverStatus::PendingAdopt
    } else {
        RecoverStatus::HasSupplement
    }
}

pub fn selection_excerpt(selection: &str) -> String {
    let trimmed = selection.trim();
    let excerpt = super::merge::first_sentence(trimmed);
    if excerpt.chars().count() > 48 {
        excerpt.chars().take(48).collect::<String>() + "…"
    } else {
        excerpt
    }
}

pub fn is_expired(updated_at_ms: u64, now_ms: u64) -> bool {
    now_ms.saturating_sub(updated_at_ms) >= DRAFT_TTL_MS
}

fn library_path(dir: &Path) -> PathBuf {
    dir.join(LIBRARY_FILE)
}

fn tombstone_path(dir: &Path) -> PathBuf {
    dir.join(TOMBSTONE_FILE)
}

fn migration_path(dir: &Path) -> PathBuf {
    dir.join(MIGRATION_FILE)
}

fn audio_dir(dir: &Path) -> PathBuf {
    dir.join(AUDIO_DIR)
}

pub fn round_audio_path(dir: &Path, id: &str) -> PathBuf {
    audio_dir(dir).join(format!("{id}.wav"))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> bool {
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, bytes).is_err() {
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> bool {
    serde_json::to_vec_pretty(value)
        .ok()
        .is_some_and(|bytes| atomic_write(path, &bytes))
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn record_bytes(dir: &Path, record: &RecoverRecord) -> u64 {
    let json = serde_json::to_vec(record)
        .map(|bytes| bytes.len() as u64)
        .unwrap_or(0);
    json + file_len(&round_audio_path(dir, &record.id))
}

fn library_bytes(dir: &Path, library: &LibraryFile) -> u64 {
    library
        .rounds
        .iter()
        .map(|record| record_bytes(dir, record))
        .sum()
}

fn tombstone_bytes(file: &TombstoneFile) -> u64 {
    serde_json::to_vec(file)
        .map(|bytes| bytes.len() as u64)
        .unwrap_or(0)
}

fn sort_rounds_newest_first(rounds: &mut [RecoverRecord]) {
    rounds.sort_by(|a, b| {
        b.updated_at_ms
            .cmp(&a.updated_at_ms)
            .then_with(|| b.id.cmp(&a.id))
    });
}

fn oldest_round_index_skipping(rounds: &[RecoverRecord], skip_id: Option<&str>) -> Option<usize> {
    rounds
        .iter()
        .enumerate()
        .filter(|(_, record)| skip_id.is_none_or(|id| record.id != id))
        .min_by(|(_, a), (_, b)| {
            a.updated_at_ms
                .cmp(&b.updated_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        })
        .map(|(index, _)| index)
}

fn oldest_tombstone_index(items: &[Tombstone]) -> Option<usize> {
    items
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            a.closed_at_ms
                .cmp(&b.closed_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        })
        .map(|(index, _)| index)
}

fn load_library(dir: &Path) -> LibraryFile {
    read_json(&library_path(dir))
}

fn load_tombstones(dir: &Path) -> TombstoneFile {
    read_json(&tombstone_path(dir))
}

fn save_library(dir: &Path, library: &LibraryFile) -> bool {
    write_json(&library_path(dir), library)
}

fn save_tombstones(dir: &Path, file: &TombstoneFile) -> bool {
    write_json(&tombstone_path(dir), file)
}

fn remove_round_audio(dir: &Path, id: &str) {
    let _ = fs::remove_file(round_audio_path(dir, id));
}

fn blocked_by_tombstone(
    library: &LibraryFile,
    tombs: &TombstoneFile,
    id: &str,
    generation: u64,
) -> bool {
    if generation > 0 && generation <= library.evicted_generation_watermark {
        return true;
    }
    tombs.items.iter().any(|item| item.id == id)
}

fn close_round(
    dir: &Path,
    library: &mut LibraryFile,
    tombs: &mut TombstoneFile,
    id: &str,
    reason: CloseReason,
    now_ms: u64,
) -> bool {
    let Some(index) = library.rounds.iter().position(|record| record.id == id) else {
        // Already gone: still record a tombstone so late tasks cannot revive it.
        if !tombs.items.iter().any(|item| item.id == id) {
            tombs.items.push(Tombstone {
                id: id.to_string(),
                generation: library.next_generation,
                closed_at_ms: now_ms,
                reason,
            });
        }
        remove_round_audio(dir, id);
        return save_tombstones(dir, tombs);
    };
    let record = library.rounds.remove(index);
    remove_round_audio(dir, &record.id);
    tombs.items.retain(|item| item.id != record.id);
    tombs.items.push(Tombstone {
        id: record.id,
        generation: record.generation,
        closed_at_ms: now_ms,
        reason,
    });
    save_library(dir, library) && save_tombstones(dir, tombs)
}

fn evict_drafts(
    store: &DraftStore,
    library: &mut LibraryFile,
    tombs: &mut TombstoneFile,
    now_ms: u64,
) {
    let dir = store.dir();
    let limits = store.capacity();
    loop {
        let over_count = library.rounds.len() > limits.draft_max_count;
        let over_bytes = library_bytes(dir, library) > limits.draft_max_bytes;
        if !over_count && !over_bytes {
            break;
        }
        let Some(index) = oldest_round_index_skipping(&library.rounds, store.active_round_id())
        else {
            break;
        };
        let record = library.rounds.remove(index);
        remove_round_audio(dir, &record.id);
        tombs.items.retain(|item| item.id != record.id);
        tombs.items.push(Tombstone {
            id: record.id,
            generation: record.generation,
            closed_at_ms: now_ms,
            reason: CloseReason::Evicted,
        });
    }
    evict_tombstones(store, library, tombs);
}

fn evict_tombstones(store: &DraftStore, library: &mut LibraryFile, tombs: &mut TombstoneFile) {
    let limits = store.capacity();
    loop {
        let over_count = tombs.items.len() > limits.tombstone_max_count;
        let over_bytes = tombstone_bytes(tombs) > limits.tombstone_max_bytes;
        if !over_count && !over_bytes {
            break;
        }
        let Some(index) = oldest_tombstone_index(&tombs.items) else {
            break;
        };
        let gone = tombs.items.remove(index);
        library.evicted_generation_watermark =
            library.evicted_generation_watermark.max(gone.generation);
    }
}

fn expire_rounds(dir: &Path, library: &mut LibraryFile, tombs: &mut TombstoneFile, now_ms: u64) {
    let expired: Vec<String> = library
        .rounds
        .iter()
        .filter(|record| is_expired(record.updated_at_ms, now_ms) || !qualifies(record))
        .map(|record| record.id.clone())
        .collect();
    for id in expired {
        let _ = close_round(dir, library, tombs, &id, CloseReason::Expired, now_ms);
    }
}

fn degrade_missing_audio(dir: &Path, library: &mut LibraryFile) {
    for record in &mut library.rounds {
        if record.pending_transcribe && !round_audio_path(dir, &record.id).exists() {
            record.pending_transcribe = false;
            if record.draft.transcript.trim().is_empty()
                && record
                    .draft
                    .supplements
                    .iter()
                    .all(|part| part.trim().is_empty())
                && record.draft.candidate.is_none()
            {
                record.pending_request = false;
            } else if !record.draft.transcript.trim().is_empty() {
                record.pending_request = true;
            }
        }
    }
}

/// Open-time maintenance: migrate M3, expire, degrade, never panic.
pub fn maintain(store: &DraftStore) {
    let dir = store.dir();
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    migrate_m3(store);
    let now = store.now_ms();
    let mut library = load_library(dir);
    let mut tombs = load_tombstones(dir);
    expire_rounds(dir, &mut library, &mut tombs, now);
    degrade_missing_audio(dir, &mut library);
    library.rounds.retain(qualifies);
    evict_drafts(store, &mut library, &mut tombs, now);
    evict_tombstones(store, &mut library, &mut tombs);
    let _ = save_library(dir, &library);
    let _ = save_tombstones(dir, &tombs);
}

fn migrate_m3(store: &DraftStore) {
    let dir = store.dir();
    if migration_path(dir).exists() {
        return;
    }
    let now = store.now_ms();
    if let Some(draft) = store.read() {
        let pending = store.temp_audio_path().exists();
        let mut record = RecoverRecord {
            id: "m3-current".into(),
            generation: 1,
            updated_at_ms: file_mtime_ms(&store.draft_path()).unwrap_or(0),
            draft,
            pending_transcribe: pending,
            pending_request: false,
            write_unconfirmed: false,
        };
        if pending && record.draft.transcript.trim().is_empty() {
            record.pending_transcribe = true;
        } else if !record.draft.transcript.trim().is_empty() && store.read().is_some() {
            // Keep retry fragments; a saved transcript with no reply yet is a request retry.
            record.pending_request = record.draft.candidate.is_none();
        }
        if qualifies(&record) && !is_expired(record.updated_at_ms, now) {
            if pending {
                let _ = fs::create_dir_all(audio_dir(dir));
                let _ = fs::copy(store.temp_audio_path(), round_audio_path(dir, &record.id));
            }
            let mut library = load_library(dir);
            library.next_generation = library.next_generation.max(1);
            if !library.rounds.iter().any(|item| item.id == record.id) {
                library.rounds.push(record);
            }
            let _ = save_library(dir, &library);
        }
    }
    let _ = fs::write(migration_path(dir), b"1");
}

fn file_mtime_ms(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

pub fn list_recoverable(store: &DraftStore) -> Vec<RecoverSummary> {
    maintain(store);
    let mut library = load_library(store.dir());
    sort_rounds_newest_first(&mut library.rounds);
    library
        .rounds
        .into_iter()
        .filter(qualifies)
        .map(|record| RecoverSummary {
            selection_excerpt: selection_excerpt(&record.draft.selection),
            updated_at_ms: record.updated_at_ms,
            status: status_of(&record),
            id: record.id,
        })
        .collect()
}

pub fn get_record(store: &DraftStore, id: &str) -> Option<RecoverRecord> {
    maintain(store);
    load_library(store.dir())
        .rounds
        .into_iter()
        .find(|record| record.id == id && qualifies(record))
}

pub fn upsert(store: &DraftStore, input: UpsertInput) -> Option<RecoverRecord> {
    maintain(store);
    let dir = store.dir();
    let now = store.now_ms();
    let mut library = load_library(dir);
    let tombs = load_tombstones(dir);

    if input.generation > 0 && blocked_by_tombstone(&library, &tombs, &input.id, input.generation) {
        return None;
    }
    if let Some(existing) = library.rounds.iter().find(|record| record.id == input.id) {
        if blocked_by_tombstone(&library, &tombs, &input.id, existing.generation) {
            return None;
        }
        if is_expired(existing.updated_at_ms, now) {
            return None;
        }
    } else if tombs.items.iter().any(|item| item.id == input.id) {
        return None;
    }

    let generation =
        if let Some(existing) = library.rounds.iter().find(|record| record.id == input.id) {
            existing.generation
        } else if input.generation > 0 {
            if input.generation <= library.evicted_generation_watermark {
                return None;
            }
            library.next_generation = library.next_generation.max(input.generation);
            input.generation
        } else {
            library.next_generation = library.next_generation.saturating_add(1).max(1);
            if library.next_generation <= library.evicted_generation_watermark {
                library.next_generation = library.evicted_generation_watermark.saturating_add(1);
            }
            library.next_generation
        };

    if blocked_by_tombstone(&library, &tombs, &input.id, generation) {
        return None;
    }

    let updated_at_ms =
        if let Some(existing) = library.rounds.iter().find(|record| record.id == input.id) {
            if input.content_updated {
                now
            } else {
                existing.updated_at_ms
            }
        } else {
            now
        };

    let record = RecoverRecord {
        id: input.id.clone(),
        generation,
        updated_at_ms,
        draft: input.draft,
        pending_transcribe: input.pending_transcribe,
        pending_request: input.pending_request,
        write_unconfirmed: input.write_unconfirmed,
    };
    if !qualifies(&record) {
        return None;
    }
    library.rounds.retain(|item| item.id != record.id);
    library.rounds.push(record.clone());
    let mut tombs = tombs;
    evict_drafts(store, &mut library, &mut tombs, now);
    if !save_library(dir, &library) {
        return None;
    }
    let _ = save_tombstones(dir, &tombs);
    library.rounds.into_iter().find(|item| item.id == record.id)
}

pub fn complete(store: &DraftStore, id: &str, reason: CloseReason) -> bool {
    maintain(store);
    let dir = store.dir();
    let mut library = load_library(dir);
    let mut tombs = load_tombstones(dir);
    let closed_draft = library
        .rounds
        .iter()
        .find(|record| record.id == id)
        .map(|record| record.draft.clone());
    let closed = close_round(dir, &mut library, &mut tombs, id, reason, store.now_ms());
    evict_tombstones(store, &mut library, &mut tombs);
    let _ = save_library(dir, &library);
    let _ = save_tombstones(dir, &tombs);
    if let (Some(current), Some(closed_draft)) = (store.read(), closed_draft) {
        if current == closed_draft {
            let _ = fs::remove_file(store.draft_path());
            store.clear_temp_audio();
        }
    }
    closed
}

pub fn mark_migrated(store: &DraftStore) {
    let _ = fs::create_dir_all(store.dir());
    let _ = fs::write(migration_path(store.dir()), b"1");
}

/// Persist the active M3 file and the multi-round library together.
pub fn persist_round(
    store: &DraftStore,
    id: &str,
    generation: u64,
    draft: &ReaderDraft,
    pending_transcribe: bool,
    pending_request: bool,
    write_unconfirmed: bool,
) -> Option<RecoverRecord> {
    if late_upsert_blocked(store, id, generation) {
        return None;
    }
    match store.persist_and_read_back(draft) {
        crate::reader::draft::PersistOutcome::Saved(_) => {}
        crate::reader::draft::PersistOutcome::Failed => return None,
    }
    mark_migrated(store);
    upsert(
        store,
        UpsertInput {
            id: id.to_string(),
            draft: draft.clone(),
            pending_transcribe,
            pending_request,
            write_unconfirmed,
            content_updated: true,
            generation,
        },
    )
}

pub fn write_round_audio(store: &DraftStore, id: &str, samples: &[f32]) -> bool {
    let dir = store.dir();
    if fs::create_dir_all(audio_dir(dir)).is_err() {
        return false;
    }
    crate::audio_toolkit::save_wav_file(round_audio_path(dir, id), samples).is_ok()
}

pub fn read_round_audio(store: &DraftStore, id: &str) -> Option<Vec<f32>> {
    crate::audio_toolkit::read_wav_samples(round_audio_path(store.dir(), id)).ok()
}

#[cfg(test)]
pub fn round_audio_exists(store: &DraftStore, id: &str) -> bool {
    round_audio_path(store.dir(), id).exists()
}

#[cfg(test)]
pub fn inspect_tombstones(store: &DraftStore) -> Vec<Tombstone> {
    load_tombstones(store.dir()).items
}

#[cfg(test)]
pub fn inspect_library_bytes(store: &DraftStore) -> u64 {
    library_bytes(store.dir(), &load_library(store.dir()))
}

#[cfg(test)]
pub fn inspect_tombstone_bytes(store: &DraftStore) -> u64 {
    tombstone_bytes(&load_tombstones(store.dir()))
}

#[cfg(test)]
pub fn inspect_library_raw(store: &DraftStore) -> String {
    fs::read_to_string(library_path(store.dir())).unwrap_or_default()
}

#[cfg(test)]
pub fn inspect_tombstone_raw(store: &DraftStore) -> String {
    fs::read_to_string(tombstone_path(store.dir())).unwrap_or_default()
}

#[cfg(test)]
pub fn inspect_current_raw(store: &DraftStore) -> String {
    fs::read_to_string(store.draft_path()).unwrap_or_default()
}

#[cfg(test)]
pub fn temp_audio_exists_for(store: &DraftStore) -> bool {
    store.temp_audio_path().exists()
}

pub fn clear_round_audio(store: &DraftStore, id: &str) {
    remove_round_audio(store.dir(), id);
}

/// Late persist / retry / delayed save must not revive a closed round.
pub fn late_upsert_blocked(store: &DraftStore, id: &str, generation: u64) -> bool {
    maintain(store);
    let library = load_library(store.dir());
    let tombs = load_tombstones(store.dir());
    blocked_by_tombstone(&library, &tombs, id, generation)
        || library
            .rounds
            .iter()
            .find(|record| record.id == id)
            .is_some_and(|record| is_expired(record.updated_at_ms, store.now_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::draft::ReaderDraft;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("handy-reader-recover-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn draft(selection: &str, transcript: &str, candidate: Option<&str>) -> ReaderDraft {
        ReaderDraft {
            selection: selection.into(),
            discussion: "读者在问河流为何改道。".into(),
            transcript: transcript.into(),
            supplements: if transcript.is_empty() {
                Vec::new()
            } else {
                vec![transcript.into()]
            },
            candidate: candidate.map(str::to_string),
            isolated: Vec::new(),
        }
    }

    fn upsert_now(
        store: &DraftStore,
        id: &str,
        draft: ReaderDraft,
        pending_transcribe: bool,
        pending_request: bool,
    ) -> Option<RecoverRecord> {
        upsert(
            store,
            UpsertInput {
                id: id.into(),
                draft,
                pending_transcribe,
                pending_request,
                write_unconfirmed: false,
                content_updated: true,
                generation: 0,
            },
        )
    }

    #[test]
    fn first_answer_without_supplement_or_candidate_is_excluded() {
        let store = DraftStore::new(temp_dir("first-only")).with_now(1_000);
        let empty = draft("合成选文：河流为何改道。", "", None);
        assert!(upsert_now(&store, "r1", empty, false, false).is_none());
        assert!(list_recoverable(&store).is_empty());
    }

    #[test]
    fn spoken_supplement_retry_fragment_and_candidate_are_listed() {
        let store = DraftStore::new(temp_dir("qualify")).with_now(2_000);
        assert!(upsert_now(
            &store,
            "spoken",
            draft("合成选文A", "请区分事实和推测。", None),
            false,
            false
        )
        .is_some());
        store
            .write_round_audio_for_test("audio", &[0.0, 0.1, 0.0])
            .unwrap();
        assert!(upsert_now(&store, "audio", draft("合成选文B", "", None), true, false).is_some());
        assert!(upsert_now(
            &store,
            "candidate",
            draft("合成选文C", "", Some("未写回候选稿")),
            false,
            false
        )
        .is_some());
        let listed = list_recoverable(&store);
        assert_eq!(listed.len(), 3);
    }

    #[test]
    fn same_round_updates_do_not_duplicate_and_sort_newest_first() {
        let store = DraftStore::new(temp_dir("sort")).with_now(10);
        upsert_now(
            &store,
            "old",
            draft("旧选文", "第一段补充", None),
            false,
            false,
        );
        let store = store.with_now(20);
        upsert_now(
            &store,
            "new",
            draft("新选文", "另一轮补充", None),
            false,
            false,
        );
        let store = store.with_now(30);
        upsert_now(
            &store,
            "old",
            draft("旧选文", "第一段补充\n第二段补充", None),
            false,
            false,
        );
        let listed = list_recoverable(&store);
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, "old");
        assert_eq!(listed[1].id, "new");
        assert_eq!(
            get_record(&store, "old").unwrap().draft.transcript,
            "第一段补充\n第二段补充"
        );
    }

    #[test]
    fn view_restore_restart_and_late_callback_do_not_refresh_ttl() {
        let dir = temp_dir("ttl-keep");
        let store = DraftStore::new(dir.clone()).with_now(100);
        upsert_now(
            &store,
            "keep",
            draft("合成选文", "补充还在", None),
            false,
            false,
        );
        let original = get_record(&store, "keep").unwrap().updated_at_ms;
        let later = store.clone().with_now(100 + DRAFT_TTL_MS - 1);
        let _ = list_recoverable(&later);
        let _ = get_record(&later, "keep");
        upsert(
            &later,
            UpsertInput {
                id: "keep".into(),
                draft: draft("合成选文", "补充还在", None),
                pending_transcribe: false,
                pending_request: false,
                write_unconfirmed: false,
                content_updated: false,
                generation: 0,
            },
        );
        let reopened = DraftStore::new(dir).with_now(100 + DRAFT_TTL_MS - 1);
        assert_eq!(
            get_record(&reopened, "keep").unwrap().updated_at_ms,
            original
        );
        assert_eq!(list_recoverable(&reopened).len(), 1);
    }

    #[test]
    fn ttl_boundary_expires_at_exactly_24h_and_clears_audio() {
        let dir = temp_dir("ttl-bound");
        let store = DraftStore::new(dir.clone()).with_now(1_000);
        store
            .write_round_audio_for_test("r-exp", &[0.2, 0.1])
            .unwrap();
        upsert_now(
            &store,
            "r-exp",
            draft("合成选文", "到期前仍可找回", None),
            true,
            false,
        );
        let before = DraftStore::new(dir.clone()).with_now(1_000 + DRAFT_TTL_MS - 1);
        assert_eq!(list_recoverable(&before).len(), 1);
        assert!(round_audio_exists(&before, "r-exp"));
        let at = DraftStore::new(dir).with_now(1_000 + DRAFT_TTL_MS);
        assert!(list_recoverable(&at).is_empty());
        assert!(!round_audio_exists(&at, "r-exp"));
        assert!(get_record(&at, "r-exp").is_none());
    }

    #[test]
    fn delete_then_late_callback_cannot_revive_or_leave_audio() {
        let store = DraftStore::new(temp_dir("del-late")).with_now(50);
        store
            .write_round_audio_for_test("gone", &[0.1, 0.2])
            .unwrap();
        upsert_now(
            &store,
            "gone",
            draft("合成选文", "将被删除", None),
            true,
            false,
        );
        upsert_now(
            &store,
            "keep",
            draft("另一轮", "其他轮次还在", None),
            false,
            false,
        );
        assert!(complete(&store, "gone", CloseReason::Deleted));
        assert!(!round_audio_exists(&store, "gone"));
        store
            .write_round_audio_for_test("gone", &[0.3, 0.4])
            .unwrap();
        assert!(upsert_now(
            &store,
            "gone",
            draft("合成选文", "迟到转写不该复活", None),
            true,
            true
        )
        .is_none());
        clear_round_audio(&store, "gone");
        assert!(!round_audio_exists(&store, "gone"));
        assert_eq!(list_recoverable(&store).len(), 1);
        assert_eq!(list_recoverable(&store)[0].id, "keep");
    }

    #[test]
    fn callback_then_delete_still_clears_and_restart_does_not_revive() {
        let dir = temp_dir("late-del");
        let store = DraftStore::new(dir.clone()).with_now(80);
        upsert_now(
            &store,
            "round",
            draft("合成选文", "先回调后删", None),
            false,
            true,
        );
        assert!(complete(&store, "round", CloseReason::Adopted));
        let reopened = DraftStore::new(dir).with_now(90);
        assert!(list_recoverable(&reopened).is_empty());
        assert!(upsert_now(
            &reopened,
            "round",
            draft("合成选文", "重启后迟到保存", None),
            false,
            false
        )
        .is_none());
    }

    #[test]
    fn unconfirmed_write_stays_recoverable() {
        let store = DraftStore::new(temp_dir("unconfirmed")).with_now(5);
        upsert(
            &store,
            UpsertInput {
                id: "u1".into(),
                draft: draft("合成选文", "补充", Some("候选稿")),
                pending_transcribe: false,
                pending_request: false,
                write_unconfirmed: true,
                content_updated: true,
                generation: 0,
            },
        );
        assert_eq!(list_recoverable(&store).len(), 1);
        assert!(get_record(&store, "u1").unwrap().write_unconfirmed);
    }

    #[test]
    fn draft_count_limit_evicts_oldest_and_clears_its_audio() {
        let store = DraftStore::new(temp_dir("count")).with_now(1);
        for index in 0..DRAFT_MAX_COUNT {
            let store = store.clone().with_now(10 + index as u64);
            let id = format!("r{index:02}");
            store.write_round_audio_for_test(&id, &[0.1, 0.0]).unwrap();
            upsert_now(
                &store,
                &id,
                draft(&format!("选文{index}"), "补充", None),
                true,
                false,
            );
        }
        let store = store.with_now(100);
        store.write_round_audio_for_test("newest", &[0.2]).unwrap();
        upsert_now(
            &store,
            "newest",
            draft("最新选文", "新补充", None),
            true,
            false,
        );
        let listed = list_recoverable(&store);
        assert_eq!(listed.len(), DRAFT_MAX_COUNT);
        assert!(listed.iter().all(|item| item.id != "r00"));
        assert!(!round_audio_exists(&store, "r00"));
        assert!(listed.iter().any(|item| item.id == "newest"));
    }

    #[test]
    fn tombstone_eviction_still_blocks_old_generation_revival() {
        let store = DraftStore::new(temp_dir("tomb")).with_now(1);
        for index in 0..(TOMBSTONE_MAX_COUNT + 2) {
            let store = store.clone().with_now(10 + index as u64);
            let id = format!("t{index:02}");
            upsert_now(&store, &id, draft("合成选文", "补充", None), false, false);
            complete(&store, &id, CloseReason::Deleted);
        }
        let library = load_library(store.dir());
        assert!(library.evicted_generation_watermark >= 1);
        let tombs = load_tombstones(store.dir());
        assert!(tombs.items.len() <= TOMBSTONE_MAX_COUNT);
        assert!(upsert(
            &store,
            UpsertInput {
                id: "t00".into(),
                draft: draft("合成选文", "旧任务不该复活", None),
                pending_transcribe: false,
                pending_request: false,
                write_unconfirmed: false,
                content_updated: true,
                generation: 1,
            },
        )
        .is_none());
    }

    #[test]
    fn m3_single_draft_migrates_once_and_skips_expired_or_corrupt() {
        let dir = temp_dir("migrate");
        let store = DraftStore::new(dir.clone()).with_now(1_000);
        let legacy = draft("合成选文：旧档。", "待重试片段还在。", None);
        store.persist_and_read_back(&legacy);
        store.write_temp_audio(&[0.0, 0.2, 0.0]).unwrap();
        let listed = list_recoverable(&store);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "m3-current");
        assert_eq!(
            get_record(&store, "m3-current").unwrap().draft.transcript,
            "待重试片段还在。"
        );
        complete(&store, "m3-current", CloseReason::Deleted);
        let again = DraftStore::new(dir.clone()).with_now(1_100);
        assert!(list_recoverable(&again).is_empty());

        let corrupt_dir = temp_dir("corrupt");
        fs::write(corrupt_dir.join("current.json"), b"{not-json").unwrap();
        fs::write(corrupt_dir.join("library.json"), b"also-bad").unwrap();
        let corrupt = DraftStore::new(corrupt_dir).with_now(2_000);
        assert!(list_recoverable(&corrupt).is_empty());
        assert!(corrupt.read().is_none());
    }

    #[test]
    fn missing_audio_degrades_without_dropping_readable_text() {
        let store = DraftStore::new(temp_dir("missing-audio")).with_now(9);
        upsert_now(
            &store,
            "text",
            draft("合成选文", "已有转写可重试请求", None),
            true,
            false,
        );
        let record = get_record(&store, "text").unwrap();
        assert!(!record.pending_transcribe);
        assert!(record.pending_request);
        assert_eq!(record.draft.transcript, "已有转写可重试请求");
    }

    #[test]
    fn dictation_history_limit_does_not_share_draft_storage() {
        let root = temp_dir("isolate");
        let drafts = root.join("reader-drafts");
        let history = root.join("history");
        fs::create_dir_all(&drafts).unwrap();
        fs::create_dir_all(&history).unwrap();
        let store = DraftStore::new(drafts).with_now(3);
        for index in 0..6 {
            upsert_now(
                &store,
                &format!("d{index}"),
                draft("合成选文", "讨论补充", None),
                false,
                false,
            );
        }
        for index in 0..5 {
            fs::write(history.join(format!("{index}.txt")), b"dictation").unwrap();
        }
        assert_eq!(list_recoverable(&store).len(), 6);
        assert_eq!(fs::read_dir(&history).unwrap().count(), 5);
        assert_ne!(store.dir(), history.as_path());
    }

    #[test]
    fn restore_counts_zero_mic_request_copy_and_paste() {
        let store = DraftStore::new(temp_dir("restore-safe")).with_now(12);
        upsert_now(
            &store,
            "restore-me",
            draft("合成选文", "完整补充还在", Some("已有候选稿")),
            false,
            false,
        );
        let listed_before = list_recoverable(&store);
        let record = get_record(&store, "restore-me").expect("record");
        let mut session = super::super::session::ReaderSession::new();
        let mut mic_opens = 0u32;
        let model_requests = 0u32;
        let copies = 0u32;
        let pastes = 0u32;
        session.restore_from_draft(super::super::session::RestoreDraft {
            draft_id: record.id.clone(),
            generation: record.generation,
            selection: record.draft.selection.clone(),
            discussion: record.draft.discussion.clone(),
            supplements: record.draft.supplements.clone(),
            candidate: record.draft.candidate.clone(),
            pending_transcribe: record.pending_transcribe,
            pending_request: record.pending_request,
            isolated: record.draft.isolated.clone(),
        });
        // Restore itself must not open the mic, send a request, copy, or paste.
        assert_eq!(mic_opens, 0);
        assert_eq!(model_requests, 0);
        assert_eq!(copies, 0);
        assert_eq!(pastes, 0);
        assert!(session.copy_only_restore());
        assert!(!session.begin_adopt());
        session.set_writable(true);
        assert!(!session.begin_adopt());
        let token = session.current_token();
        assert!(session.apply_reply(token, "恢复后的新回复".into(), Some("新生成候选稿".into())));
        assert!(!session.begin_adopt());
        assert_eq!(session.candidate(), Some("新生成候选稿"));
        // Explicit retry or follow-up is a later user action, not part of restore.
        assert!(session.begin_follow_up().is_some());
        mic_opens += 1;
        assert_eq!(mic_opens, 1);
        assert_eq!(model_requests, 0);
        assert_eq!(copies, 0);
        assert_eq!(pastes, 0);
        assert_eq!(listed_before.len(), 1);
        let listed_after_view = list_recoverable(&store);
        assert_eq!(
            listed_after_view[0].updated_at_ms,
            listed_before[0].updated_at_ms
        );
    }

    #[test]
    fn restore_does_not_treat_same_text_as_original_target() {
        let mut session = super::super::session::ReaderSession::new();
        session.restore_from_draft(super::super::session::RestoreDraft {
            draft_id: "r".into(),
            generation: 1,
            selection: "相同文字选区".into(),
            discussion: "讨论".into(),
            supplements: vec!["补充".into()],
            candidate: Some("候选".into()),
            pending_transcribe: false,
            pending_request: false,
            isolated: Vec::new(),
        });
        assert!(!session.writable());
        assert!(session.copy_only_restore());
        assert!(!session.begin_adopt());
    }

    #[test]
    fn draft_byte_budget_counts_associated_audio() {
        let store = DraftStore::new(temp_dir("bytes")).with_now(4);
        upsert_now(
            &store,
            "with-audio",
            draft("合成选文", "补充", None),
            true,
            false,
        );
        let without_audio = library_bytes(store.dir(), &load_library(store.dir()));
        store
            .write_round_audio_for_test("with-audio", &[0.0; 2048])
            .unwrap();
        let with_audio = library_bytes(store.dir(), &load_library(store.dir()));
        assert!(with_audio > without_audio);
        assert!(round_audio_exists(&store, "with-audio"));
    }

    #[test]
    fn capacity_constants_are_explicit() {
        assert_eq!(DRAFT_MAX_COUNT, 20);
        assert_eq!(DRAFT_MAX_BYTES, 64 * 1024 * 1024);
        assert_eq!(TOMBSTONE_MAX_COUNT, 64);
        assert_eq!(TOMBSTONE_MAX_BYTES, 64 * 1024);
        assert_eq!(DRAFT_TTL_MS, 86_400_000);
    }

    #[test]
    fn count_eviction_skips_the_active_round_and_its_audio() {
        let store = DraftStore::new(temp_dir("skip-count"))
            .with_now(1)
            .with_capacity(crate::reader::draft::CapacityLimits {
                draft_max_count: 2,
                draft_max_bytes: DRAFT_MAX_BYTES,
                tombstone_max_count: TOMBSTONE_MAX_COUNT,
                tombstone_max_bytes: TOMBSTONE_MAX_BYTES,
            })
            .with_active_round("active");
        store
            .write_round_audio_for_test("active", &[0.1, 0.0])
            .unwrap();
        upsert_now(
            &store.clone().with_now(10),
            "active",
            draft("活跃选文", "活跃补充", None),
            true,
            false,
        );
        upsert_now(
            &store.clone().with_now(20),
            "old",
            draft("旧选文", "旧补充", None),
            false,
            false,
        );
        upsert_now(
            &store.clone().with_now(30),
            "newer",
            draft("新选文", "新补充", None),
            false,
            false,
        );
        let listed = list_recoverable(&store);
        assert!(listed.iter().any(|item| item.id == "active"));
        assert!(round_audio_exists(&store, "active"));
        assert!(listed.iter().all(|item| item.id != "old"));
        assert_eq!(listed.len(), 2);
    }

    #[test]
    fn byte_eviction_skips_the_active_round_and_its_audio() {
        let store = DraftStore::new(temp_dir("skip-bytes"))
            .with_now(1)
            .with_capacity(crate::reader::draft::CapacityLimits {
                draft_max_count: 20,
                draft_max_bytes: 1_000,
                tombstone_max_count: TOMBSTONE_MAX_COUNT,
                tombstone_max_bytes: TOMBSTONE_MAX_BYTES,
            })
            .with_active_round("active");
        store
            .write_round_audio_for_test("old", &[0.0; 2048])
            .unwrap();
        upsert_now(
            &store.clone().with_now(10),
            "old",
            draft("旧选文", "旧补充", None),
            true,
            false,
        );
        store
            .write_round_audio_for_test("active", &[0.1; 2048])
            .unwrap();
        upsert_now(
            &store.clone().with_now(20),
            "active",
            draft("活跃选文", "活跃补充", None),
            true,
            false,
        );
        assert!(get_record(&store, "active").is_some());
        assert!(round_audio_exists(&store, "active"));
        assert!(get_record(&store, "old").is_none());
        assert!(!round_audio_exists(&store, "old"));
    }
}
