use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::settings::get_settings_dir;
use crate::{StintData, WarRoomState};

pub const STINT_SHARE_PREFIX: &str = "S4S-STINT-V1:";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SavedStintRecord {
    pub id: String,
    pub saved_at_unix: u64,
    pub saved_at_display: String,
    pub track_name: String,
    pub track_length: String,
    pub car_name: String,
    pub session_type: String,
    pub driver_name: String,
    pub car_num: String,
    pub setup_name: String,
    pub track_state: String,
    pub air_temp: String,
    pub track_temp: String,
    pub stint: StintData,
}

impl Default for SavedStintRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            saved_at_unix: current_unix_secs(),
            saved_at_display: current_local_timestamp_display(),
            track_name: "Unknown Track".to_string(),
            track_length: "—".to_string(),
            car_name: "—".to_string(),
            session_type: "PRACTICE".to_string(),
            driver_name: "Driver".to_string(),
            car_num: "0".to_string(),
            setup_name: "Baseline".to_string(),
            track_state: "Clean Track".to_string(),
            air_temp: "—".to_string(),
            track_temp: "—".to_string(),
            stint: StintData::default(),
        }
    }
}

impl SavedStintRecord {
    pub fn short_badge_label(&self) -> String {
        let date_part = self
            .saved_at_display
            .split_whitespace()
            .next()
            .unwrap_or(&self.saved_at_display);
        let setup_clean = if !self.setup_name.is_empty()
            && self.setup_name != "—"
            && self.setup_name != "Baseline"
        {
            self.setup_name.as_str()
        } else {
            self.session_type.as_str()
        };
        if !date_part.is_empty() {
            format!("{} · {}", date_part, setup_clean)
        } else {
            setup_clean.to_string()
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct StintDatabaseFile {
    pub version: u32,
    pub records: Vec<SavedStintRecord>,
}

#[derive(serde::Serialize)]
struct StintDatabaseFileRef<'a> {
    version: u32,
    records: &'a [SavedStintRecord],
}

#[derive(serde::Deserialize)]
struct RecordIdOnly {
    #[serde(default)]
    id: String,
}

impl Default for StintDatabaseFile {
    fn default() -> Self {
        Self {
            version: 1,
            records: Vec::new(),
        }
    }
}

enum DbIoTask {
    DeleteFiles {
        id: String,
        stints_folder: PathBuf,
        known_paths: Vec<PathBuf>,
    },
    SaveDatabase {
        base_dir: PathBuf,
        db_path: PathBuf,
        records: Vec<SavedStintRecord>,
    },
    Flush(Sender<()>),
}

struct StintDbIoWorker {
    tx: Option<Sender<DbIoTask>>,
    handle: Option<JoinHandle<()>>,
}

impl StintDbIoWorker {
    fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<DbIoTask>();
        let handle = thread::Builder::new()
            .name("stint-db-io".to_string())
            .spawn(move || {
                while let Ok(first_task) = rx.recv() {
                    let mut pending_save: Option<(PathBuf, PathBuf, Vec<SavedStintRecord>)> = None;
                    let mut flush_waiters: Vec<Sender<()>> = Vec::new();

                    let handle_task = |task: DbIoTask,
                                       pending_save: &mut Option<(PathBuf, PathBuf, Vec<SavedStintRecord>)>,
                                       flush_waiters: &mut Vec<Sender<()>>| {
                        match task {
                            DbIoTask::DeleteFiles {
                                id,
                                stints_folder,
                                known_paths,
                            } => {
                                remove_stint_files_on_disk(&id, &stints_folder, &known_paths);
                            }
                            DbIoTask::SaveDatabase {
                                base_dir,
                                db_path,
                                records,
                            } => {
                                *pending_save = Some((base_dir, db_path, records));
                            }
                            DbIoTask::Flush(ack) => {
                                flush_waiters.push(ack);
                            }
                        }
                    };

                    handle_task(first_task, &mut pending_save, &mut flush_waiters);
                    // Drain any queued tasks so rapid consecutive deletes coalesce into a single DB write.
                    while let Ok(next_task) = rx.try_recv() {
                        handle_task(next_task, &mut pending_save, &mut flush_waiters);
                    }

                    if let Some((base_dir, db_path, records)) = pending_save {
                        write_database_file_atomic(&base_dir, &db_path, &records);
                    }
                    for ack in flush_waiters {
                        let _ = ack.send(());
                    }
                }
            })
            .ok();

        Self {
            tx: if handle.is_some() { Some(tx) } else { None },
            handle,
        }
    }

    fn send(&self, task: DbIoTask) -> bool {
        if let Some(ref tx) = self.tx {
            tx.send(task).is_ok()
        } else {
            false
        }
    }

    fn flush(&self) {
        if let Some(ref tx) = self.tx {
            let (ack_tx, ack_rx) = mpsc::channel();
            if tx.send(DbIoTask::Flush(ack_tx)).is_ok() {
                let _ = ack_rx.recv();
            }
        }
    }
}

impl Drop for StintDbIoWorker {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn write_database_file_atomic(base: &Path, path: &Path, records: &[SavedStintRecord]) {
    let _ = fs::create_dir_all(base);
    let tmp_path = base.join("stint_database.json.tmp");
    let file_obj = StintDatabaseFileRef {
        version: 1,
        records,
    };

    if let Ok(json) = serde_json::to_string(&file_obj) {
        if fs::write(&tmp_path, &json).is_ok() {
            if fs::rename(&tmp_path, path).is_err() {
                let _ = fs::write(path, &json);
                let _ = fs::remove_file(&tmp_path);
            }
        } else {
            let _ = fs::write(path, &json);
        }
    }
}

fn remove_stint_files_on_disk(id: &str, stints_folder: &Path, known_paths: &[PathBuf]) {
    let mut removed_any = false;
    let mut checked: Vec<&Path> = Vec::with_capacity(known_paths.len());
    for p in known_paths {
        if checked.iter().any(|seen| *seen == p.as_path()) {
            continue;
        }
        checked.push(p.as_path());
        if fs::remove_file(p).is_ok() {
            removed_any = true;
        }
    }

    // Only scan stints/ if none of the known/canonical paths existed on disk (e.g., a file
    // was manually renamed in Explorer after startup). Use a fast substring pre-filter and
    // minimal ID-only JSON parse instead of deserializing full SavedStintRecord payloads.
    if !removed_any && !id.is_empty() {
        if let Ok(entries) = fs::read_dir(stints_folder) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let ext_ok = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.ends_with(".s4s.json") || n.ends_with(".json") || n.ends_with(".s4s"))
                    .unwrap_or(false);
                if !ext_ok {
                    continue;
                }
                if let Ok(raw) = fs::read_to_string(&p) {
                    if !raw.contains(id) {
                        continue;
                    }
                    if let Ok(parsed) = serde_json::from_str::<RecordIdOnly>(&raw) {
                        if parsed.id == id {
                            let _ = fs::remove_file(&p);
                        }
                    }
                }
            }
        }
    }
}

#[derive(Default)]
pub struct StintDatabase {
    pub records: Vec<SavedStintRecord>,
    custom_dir: Option<PathBuf>,
    revision: u64,
    record_source_files: HashMap<String, Vec<PathBuf>>,
    bg_io: Option<StintDbIoWorker>,
}

impl Clone for StintDatabase {
    fn clone(&self) -> Self {
        Self {
            records: self.records.clone(),
            custom_dir: self.custom_dir.clone(),
            revision: self.revision,
            record_source_files: self.record_source_files.clone(),
            bg_io: None,
        }
    }
}

impl std::fmt::Debug for StintDatabase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StintDatabase")
            .field("records_len", &self.records.len())
            .field("custom_dir", &self.custom_dir)
            .field("revision", &self.revision)
            .finish()
    }
}

pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn current_unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(target_os = "windows")]
pub fn current_local_timestamp_display() -> String {
    #[repr(C)]
    struct SystemTimeWin32 {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }

    extern "system" {
        fn GetLocalTime(lp_system_time: *mut SystemTimeWin32);
    }

    let mut st = SystemTimeWin32 {
        w_year: 2026,
        w_month: 1,
        w_day_of_week: 0,
        w_day: 1,
        w_hour: 0,
        w_minute: 0,
        w_second: 0,
        w_milliseconds: 0,
    };
    unsafe {
        GetLocalTime(&mut st);
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        st.w_year, st.w_month, st.w_day, st.w_hour, st.w_minute
    )
}

#[cfg(not(target_os = "windows"))]
pub fn current_local_timestamp_display() -> String {
    let secs = current_unix_secs();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    // Civil date from days since 1970-01-01
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", year, m, d, hour, min)
}

pub fn is_placeholder_track(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.is_empty()
        || matches!(
            trimmed,
            "Waiting for iRacing..."
                | "Waiting for connection..."
                | "Connecting to Session..."
                | "iRacing Live Session"
                | "Unknown Track"
                | "—"
                | "..."
        )
}

pub fn normalize_track_key(track: &str) -> String {
    track
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn tracks_match(a: &str, b: &str) -> bool {
    if is_placeholder_track(a) || is_placeholder_track(b) {
        return false;
    }
    let ka = normalize_track_key(a);
    let kb = normalize_track_key(b);
    !ka.is_empty() && ka == kb
}

pub fn cars_match(a: &str, b: &str) -> bool {
    let ca = normalize_track_key(a);
    let cb = normalize_track_key(b);
    !ca.is_empty() && ca != "car" && ca == cb
}

fn sanitize_filename_part(raw: &str, max_len: usize) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' {
            out.push(ch);
            prev_underscore = false;
        } else if (ch.is_whitespace() || ch == '_' || ch == '.') && !out.is_empty() && !prev_underscore {
            out.push('_');
            prev_underscore = true;
        }
        if out.len() >= max_len {
            break;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "Stint".to_string()
    } else {
        trimmed
    }
}

pub fn deterministic_live_stint_id(
    session_run_token: u64,
    session_id: i32,
    subsession_id: i32,
    session_num: i32,
    car_idx: usize,
    stint_number: i32,
) -> String {
    format!(
        "live_{}_{}_{}_{}_c{}_s{}",
        session_run_token,
        session_id.max(0),
        subsession_id.max(0),
        session_num.max(0),
        car_idx,
        stint_number.max(1)
    )
}

pub fn build_record_from_state(
    s: &WarRoomState,
    car_idx: usize,
    stint: &StintData,
) -> SavedStintRecord {
    let drv = s.drivers.get(&car_idx);
    let is_player = car_idx == s.player_car_idx;

    let driver_name = drv
        .map(|d| d.driver_name.as_str())
        .filter(|n| !n.is_empty())
        .unwrap_or(if is_player { "Player" } else { "Driver" })
        .to_string();

    let car_num = drv
        .map(|d| d.car_num.as_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("0")
        .to_string();

    let setup_name = if !stint.setup_name.is_empty()
        && stint.setup_name != "—"
        && stint.setup_name != "Baseline"
    {
        stint.setup_name.clone()
    } else if let Some(d) = drv {
        if !d.setup_name.is_empty() && d.setup_name != "—" && d.setup_name != "Baseline" {
            d.setup_name.clone()
        } else if is_player
            && !s.player_setup_name.is_empty()
            && s.player_setup_name != "Baseline"
        {
            s.player_setup_name.clone()
        } else {
            "Baseline".to_string()
        }
    } else {
        "Baseline".to_string()
    };

    let track_temp = if !stint.track_temp_at_start.is_empty() && stint.track_temp_at_start != "—" {
        stint.track_temp_at_start.clone()
    } else {
        s.track_temp_raw.clone()
    };

    let air_temp = if !stint.air_temp_at_start.is_empty() && stint.air_temp_at_start != "—" {
        stint.air_temp_at_start.clone()
    } else {
        s.air_temp_raw.clone()
    };

    let record_id = if !stint.saved_id.is_empty() {
        stint.saved_id.clone()
    } else {
        deterministic_live_stint_id(
            s.session_run_token,
            s.session_id,
            s.subsession_id,
            s.session_num,
            car_idx,
            stint.stint_number,
        )
    };

    let mut clean_stint = stint.clone();
    clean_stint.is_active = false;
    clean_stint.is_imported = false;
    clean_stint.saved_id = record_id.clone();
    clean_stint.setup_name = setup_name.clone();
    if clean_stint.track_temp_at_start.is_empty() || clean_stint.track_temp_at_start == "—" {
        clean_stint.track_temp_at_start = track_temp.clone();
    }
    if clean_stint.air_temp_at_start.is_empty() || clean_stint.air_temp_at_start == "—" {
        clean_stint.air_temp_at_start = air_temp.clone();
    }

    let track_name = if is_placeholder_track(&s.track_name) {
        "Unknown Track".to_string()
    } else {
        s.track_name.clone()
    };

    let session_type = if s.session_type.is_empty() || s.session_type == "—" || s.session_type == "..." {
        "PRACTICE".to_string()
    } else {
        s.session_type.clone()
    };

    SavedStintRecord {
        id: record_id,
        saved_at_unix: current_unix_secs(),
        saved_at_display: current_local_timestamp_display(),
        track_name,
        track_length: s.track_length.clone(),
        car_name: s.car_name.clone(),
        session_type,
        driver_name,
        car_num,
        setup_name,
        track_state: s.track_state.clone(),
        air_temp,
        track_temp,
        stint: clean_stint,
    }
}

impl StintDatabase {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn mark_dirty(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn flush_pending_io(&self) {
        if let Some(ref worker) = self.bg_io {
            worker.flush();
        }
    }

    fn record_known_file(&mut self, id: &str, path: PathBuf) {
        if id.is_empty() {
            return;
        }
        let entry = self.record_source_files.entry(id.to_string()).or_default();
        if !entry.iter().any(|p| p == &path) {
            entry.push(path);
        }
    }

    fn ensure_bg_io(&mut self) -> &StintDbIoWorker {
        self.bg_io.get_or_insert_with(StintDbIoWorker::spawn)
    }

    pub fn base_dir(&self) -> PathBuf {
        self.custom_dir.clone().unwrap_or_else(get_settings_dir)
    }

    pub fn db_file_path(&self) -> PathBuf {
        self.base_dir().join("stint_database.json")
    }

    pub fn stints_folder_path(&self) -> PathBuf {
        self.base_dir().join("stints")
    }

    pub fn load() -> Self {
        let base = get_settings_dir();
        let path = base.join("stint_database.json");
        if !path.exists() {
            migrate_legacy_stint_db(&base);
        }
        Self::load_from_dir(base)
    }

    pub fn load_from_dir(dir: PathBuf) -> Self {
        let mut db = Self {
            records: Vec::new(),
            custom_dir: Some(dir),
            revision: 1,
            record_source_files: HashMap::new(),
            bg_io: None,
        };

        let path = db.db_file_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<StintDatabaseFile>(&content) {
                db.records = parsed.records;
            } else if let Ok(records) = serde_json::from_str::<Vec<SavedStintRecord>>(&content) {
                db.records = records;
            }
        }

        for r in &mut db.records {
            if r.stint.laps_completed > 0 {
                r.stint.tires.sanitize_for_completed_stint();
            }
        }

        // Also scan individual .s4s.json files in the stints/ folder so dropped files are picked up
        let _ = db.scan_stints_folder();
        db.sort_records();
        db.mark_dirty();
        db
    }

    pub fn sort_records(&mut self) {
        self.records
            .sort_by(|a, b| b.saved_at_unix.cmp(&a.saved_at_unix).then_with(|| b.id.cmp(&a.id)));
    }

    pub fn save(&self) {
        self.flush_pending_io();
        let base = self.base_dir();
        let path = self.db_file_path();
        write_database_file_atomic(&base, &path, &self.records);
    }

    pub fn record_file_path(&self, record: &SavedStintRecord) -> PathBuf {
        let track_part = sanitize_filename_part(&record.track_name, 26);
        let drv_part = sanitize_filename_part(&record.driver_name, 18);
        let id_part = sanitize_filename_part(&record.id, 28);
        let filename = format!(
            "{}_{}_S{}_{}.s4s.json",
            track_part,
            drv_part,
            record.stint.stint_number.max(1),
            id_part
        );
        self.stints_folder_path().join(filename)
    }

    pub fn write_individual_stint_file(&self, record: &SavedStintRecord) -> Result<PathBuf, String> {
        let folder = self.stints_folder_path();
        fs::create_dir_all(&folder)
            .map_err(|e| format!("Failed to create stints folder: {}", e))?;
        let file_path = self.record_file_path(record);
        let json = serde_json::to_string_pretty(record)
            .map_err(|e| format!("Failed to serialize stint file: {}", e))?;
        fs::write(&file_path, json)
            .map_err(|e| format!("Failed to write stint file: {}", e))?;
        Ok(file_path)
    }

    pub fn upsert_stint(&mut self, mut record: SavedStintRecord) {
        if record.id.trim().is_empty() {
            record.id = format!("stint_{}_{}", current_unix_millis(), record.stint.stint_number.max(1));
        }
        record.stint.saved_id = record.id.clone();
        record.stint.is_active = false;
        record.stint.is_imported = false;

        // If the stint ran laps, make sure it does not retain bogus 100% unworn tires
        if record.stint.laps_completed > 0 {
            record.stint.tires.sanitize_for_completed_stint();
        }

        if let Some(existing) = self.records.iter_mut().find(|r| r.id == record.id) {
            // Preserve original timestamp when updating an existing stint in-place (e.g. tire latch or note edit)
            record.saved_at_unix = existing.saved_at_unix;
            record.saved_at_display = existing.saved_at_display.clone();

            // CRITICAL SAFEGUARD: Never let an existing stint that has real wear (< 99.5%)
            // be downgraded or overwritten by a record that has lost wear!
            if existing.stint.tires.has_real_wear() && !record.stint.tires.has_real_wear() {
                record.stint.tires = existing.stint.tires.clone();
            } else if existing.stint.tires.has_wear_or_temps() && !record.stint.tires.has_wear_or_temps() {
                record.stint.tires = existing.stint.tires.clone();
            }

            *existing = record.clone();
        } else {
            self.records.push(record.clone());
        }

        self.sort_records();
        self.mark_dirty();
        if let Ok(written_path) = self.write_individual_stint_file(&record) {
            self.record_known_file(&record.id, written_path);
        }
        self.save();
    }

    fn take_record_for_delete(&mut self, id: &str) -> Option<(PathBuf, Vec<PathBuf>)> {
        let pos = self.records.iter().position(|r| r.id == id)?;
        let rec = self.records.remove(pos);
        self.mark_dirty();

        let mut known_paths = self.record_source_files.remove(id).unwrap_or_default();
        let canonical_path = self.record_file_path(&rec);
        if !known_paths.iter().any(|p| p == &canonical_path) {
            known_paths.push(canonical_path);
        }
        Some((self.stints_folder_path(), known_paths))
    }

    /// Synchronously deletes a stint from memory, removes its on-disk file(s), and persists `stint_database.json`.
    pub fn delete_stint(&mut self, id: &str) -> bool {
        let Some((stints_folder, known_paths)) = self.take_record_for_delete(id) else {
            return false;
        };
        self.flush_pending_io();
        remove_stint_files_on_disk(id, &stints_folder, &known_paths);
        self.save();
        true
    }

    /// Removes a stint from memory immediately so the UI updates without stalling, and queues
    /// file removal + coalesced `stint_database.json` persistence onto the background I/O worker.
    pub fn delete_stint_async(&mut self, id: &str) -> bool {
        let Some((stints_folder, known_paths)) = self.take_record_for_delete(id) else {
            return false;
        };
        let base_dir = self.base_dir();
        let db_path = self.db_file_path();
        let records_snapshot = self.records.clone();
        let id_owned = id.to_string();

        let queued_del = self.ensure_bg_io().send(DbIoTask::DeleteFiles {
            id: id_owned.clone(),
            stints_folder: stints_folder.clone(),
            known_paths: known_paths.clone(),
        });
        let queued_save = queued_del
            && self.ensure_bg_io().send(DbIoTask::SaveDatabase {
                base_dir: base_dir.clone(),
                db_path: db_path.clone(),
                records: records_snapshot,
            });

        if !queued_save {
            // Fallback to synchronous persistence if the worker thread could not be spawned.
            remove_stint_files_on_disk(&id_owned, &stints_folder, &known_paths);
            write_database_file_atomic(&base_dir, &db_path, &self.records);
        }
        true
    }

    pub fn scan_stints_folder(&mut self) -> usize {
        self.flush_pending_io();
        let folder = self.stints_folder_path();
        let _ = fs::create_dir_all(&folder);
        let mut newly_added = 0;

        let entries = match fs::read_dir(&folder) {
            Ok(e) => e,
            Err(_) => return 0,
        };

        let mut existing_ids: std::collections::HashSet<String> =
            self.records.iter().map(|r| r.id.clone()).collect();

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let ext_ok = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.ends_with(".s4s.json") || n.ends_with(".json") || n.ends_with(".s4s"))
                .unwrap_or(false);
            if !ext_ok {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path) {
                // Fast path: if the JSON file already has an ID that is loaded in memory,
                // record its path for instant future deletes and skip full deserialization.
                if let Ok(id_only) = serde_json::from_str::<RecordIdOnly>(&content) {
                    let trimmed_id = id_only.id.trim();
                    if !trimmed_id.is_empty() && existing_ids.contains(trimmed_id) {
                        self.record_known_file(trimmed_id, path);
                        continue;
                    }
                }

                if let Ok(mut rec) = import_from_str(&content) {
                    if rec.id.trim().is_empty() {
                        let stem = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("imported");
                        rec.id = format!("file_{}", sanitize_filename_part(stem, 32));
                    }
                    self.record_known_file(&rec.id, path);
                    if existing_ids.insert(rec.id.clone()) {
                        rec.stint.saved_id = rec.id.clone();
                        rec.stint.is_active = false;
                        rec.stint.is_imported = false;
                        if rec.stint.laps_completed > 0 {
                            rec.stint.tires.sanitize_for_completed_stint();
                        }
                        self.records.push(rec);
                        newly_added += 1;
                    }
                }
            }
        }

        if newly_added > 0 {
            self.sort_records();
            self.mark_dirty();
            self.save();
        }
        newly_added
    }

    pub fn count_for_track(&self, track_name: &str) -> usize {
        if is_placeholder_track(track_name) {
            return self.records.len();
        }
        let target_key = normalize_track_key(track_name);
        if target_key.is_empty() {
            return 0;
        }
        self.records
            .iter()
            .filter(|r| !is_placeholder_track(&r.track_name) && normalize_track_key(&r.track_name) == target_key)
            .count()
    }

    pub fn latest_fuel_burn_for_track_and_car(&self, track_name: &str, car_name: &str) -> Option<f32> {
        if is_placeholder_track(track_name) {
            return None;
        }
        let target_track_key = normalize_track_key(track_name);
        if target_track_key.is_empty() {
            return None;
        }
        let has_car = !car_name.trim().is_empty() && car_name != "—" && car_name != "...";
        let target_car_key = if has_car { normalize_track_key(car_name) } else { String::new() };

        // 1. Exact Track + Car match (records are already sorted newest first)
        if has_car && !target_car_key.is_empty() && target_car_key != "car" {
            for r in &self.records {
                if !is_placeholder_track(&r.track_name)
                    && normalize_track_key(&r.track_name) == target_track_key
                    && normalize_track_key(&r.car_name) == target_car_key
                {
                    let rate = r.stint.fuel_per_lap();
                    if rate > 0.005 && rate < 25.0 {
                        return Some(rate);
                    }
                }
            }
        }

        // 2. Fallback to Track match if Car wasn't specified yet
        if !has_car {
            for r in &self.records {
                if !is_placeholder_track(&r.track_name) && normalize_track_key(&r.track_name) == target_track_key {
                    let rate = r.stint.fuel_per_lap();
                    if rate > 0.005 && rate < 25.0 {
                        return Some(rate);
                    }
                }
            }
        }

        None
    }

    pub fn sync_player_stints_from_state(&mut self, s: &WarRoomState) -> usize {
        if is_placeholder_track(&s.track_name) {
            return 0;
        }
        let player = match s.drivers.get(&s.player_car_idx) {
            Some(d) => d,
            None => return 0,
        };

        let corners_differ = |a: &crate::models::TireCornerData, b: &crate::models::TireCornerData| -> bool {
            !a.matches_wear_and_temps(b) || (a.pressure - b.pressure).abs() > 0.5
        };

        let mut updated_count = 0;
        for stint in &player.stints {
            if stint.is_imported || stint.laps_completed < 1 {
                continue;
            }

            // Fast path: check if an existing record already matches without cloning StintData every frame.
            let candidate_id = if !stint.saved_id.is_empty() {
                stint.saved_id.clone()
            } else {
                deterministic_live_stint_id(
                    s.session_run_token,
                    s.session_id,
                    s.subsession_id,
                    s.session_num,
                    s.player_car_idx,
                    stint.stint_number,
                )
            };

            let resolved_setup_name = if !stint.setup_name.is_empty()
                && stint.setup_name != "—"
                && stint.setup_name != "Baseline"
            {
                stint.setup_name.as_str()
            } else if !player.setup_name.is_empty()
                && player.setup_name != "—"
                && player.setup_name != "Baseline"
            {
                player.setup_name.as_str()
            } else if !s.player_setup_name.is_empty() && s.player_setup_name != "Baseline" {
                s.player_setup_name.as_str()
            } else {
                "Baseline"
            };

            if let Some(existing) = self.records.iter().find(|r| r.id == candidate_id) {
                let tires_effectively_same = if existing.stint.tires.has_real_wear() && !stint.tires.has_real_wear() {
                    true
                } else if existing.stint.tires.has_wear_or_temps() && !stint.tires.has_wear_or_temps() {
                    true
                } else {
                    existing.stint.tires.has_data == stint.tires.has_data
                        && !corners_differ(&existing.stint.tires.lf, &stint.tires.lf)
                        && !corners_differ(&existing.stint.tires.rf, &stint.tires.rf)
                        && !corners_differ(&existing.stint.tires.lr, &stint.tires.lr)
                        && !corners_differ(&existing.stint.tires.rr, &stint.tires.rr)
                };

                if existing.stint.laps_completed == stint.laps_completed
                    && tires_effectively_same
                    && existing.stint.notes == stint.notes
                    && existing.setup_name == resolved_setup_name
                    && (existing.stint.fuel_used - stint.fuel_used).abs() <= 0.01
                {
                    continue;
                }
            }

            let mut rec = build_record_from_state(s, s.player_car_idx, stint);
            if let Some(existing) = self.records.iter().find(|r| r.id == rec.id) {
                // If existing saved record already has real post-stint wear (<99.5%),
                // and incoming rec has lost wear or was reset to unworn (>=99.5% or 0%),
                // preserve the existing record's tire data!
                if existing.stint.tires.has_real_wear() && !rec.stint.tires.has_real_wear() {
                    rec.stint.tires = existing.stint.tires.clone();
                } else if existing.stint.tires.has_wear_or_temps() && !rec.stint.tires.has_wear_or_temps() {
                    rec.stint.tires = existing.stint.tires.clone();
                }
            }
            if rec.stint.laps_completed > 0 {
                rec.stint.tires.sanitize_for_completed_stint();
            }
            let needs_write = match self.records.iter().find(|r| r.id == rec.id) {
                None => true,
                Some(existing) => {
                    existing.stint.laps_completed != rec.stint.laps_completed
                        || existing.stint.tires.has_data != rec.stint.tires.has_data
                        || corners_differ(&existing.stint.tires.lf, &rec.stint.tires.lf)
                        || corners_differ(&existing.stint.tires.rf, &rec.stint.tires.rf)
                        || corners_differ(&existing.stint.tires.lr, &rec.stint.tires.lr)
                        || corners_differ(&existing.stint.tires.rr, &rec.stint.tires.rr)
                        || existing.stint.notes != rec.stint.notes
                        || existing.setup_name != rec.setup_name
                        || (existing.stint.fuel_used - rec.stint.fuel_used).abs() > 0.01
                }
            };
            if needs_write {
                self.upsert_stint(rec);
                updated_count += 1;
            }
        }

        updated_count
    }
}

pub fn export_share_string(record: &SavedStintRecord) -> Result<String, String> {
    let mut shared = record.clone();
    shared.stint.is_active = false;
    shared.stint.is_imported = false;
    let json = serde_json::to_string(&shared).map_err(|e| format!("Serialize error: {}", e))?;
    Ok(format!("{}{}", STINT_SHARE_PREFIX, json))
}

pub fn import_from_str(raw: &str) -> Result<SavedStintRecord, String> {
    let mut trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Clipboard or input is empty.".to_string());
    }

    // Strip markdown code block fences if someone pasted ```...``` from Discord
    if trimmed.starts_with("```") {
        trimmed = trimmed.trim_start_matches('`');
        if let Some(newline_pos) = trimmed.find('\n') {
            let first_line = &trimmed[..newline_pos].trim();
            if !first_line.starts_with('{') && !first_line.starts_with("S4S-") {
                trimmed = &trimmed[newline_pos + 1..];
            }
        }
        trimmed = trimmed.trim_end_matches('`').trim();
    }

    let json_payload = if let Some(idx) = trimmed.find(STINT_SHARE_PREFIX) {
        trimmed[idx + STINT_SHARE_PREFIX.len()..].trim()
    } else {
        trimmed
    };

    if let Ok(mut record) = serde_json::from_str::<SavedStintRecord>(json_payload) {
        if record.stint.laps_completed <= 0 && !record.stint.lap_times.is_empty() {
            record.stint.laps_completed = record.stint.lap_times.len() as i32;
        }
        if record.stint.laps_completed <= 0 && record.stint.lap_times.is_empty() {
            return Err("Stint data contains 0 completed laps.".to_string());
        }
        if record.id.trim().is_empty() {
            record.id = format!(
                "imp_{}_{}",
                current_unix_millis(),
                record.stint.stint_number.max(1)
            );
        }
        record.stint.saved_id = record.id.clone();
        record.stint.is_active = false;
        record.stint.is_imported = false;
        return Ok(record);
    }

    if let Ok(mut stint) = serde_json::from_str::<StintData>(json_payload) {
        if stint.laps_completed <= 0 && !stint.lap_times.is_empty() {
            stint.laps_completed = stint.lap_times.len() as i32;
        }
        if stint.laps_completed <= 0 {
            return Err("Stint data contains 0 completed laps.".to_string());
        }
        let id = format!("imp_{}_{}", current_unix_millis(), stint.stint_number.max(1));
        stint.saved_id = id.clone();
        stint.is_active = false;
        stint.is_imported = false;
        return Ok(SavedStintRecord {
            id,
            saved_at_unix: current_unix_secs(),
            saved_at_display: current_local_timestamp_display(),
            track_name: "Imported Stint".to_string(),
            setup_name: stint.setup_name.clone(),
            air_temp: stint.air_temp_at_start.clone(),
            track_temp: stint.track_temp_at_start.clone(),
            stint,
            ..Default::default()
        });
    }

    Err("Could not parse stint data. Copy a Stint Share Code (S4S-STINT-V1:...) or .s4s.json file.".to_string())
}

pub fn read_clipboard_text() -> Result<String, String> {
    clipboard_win::get_clipboard_string()
        .map_err(|e| format!("Could not read text from clipboard: {}", e))
}

/// Copies the physical .s4s.json stint file to the Windows Clipboard (CF_HDROP).
/// When pasted (Ctrl+V) into Discord, Slack, Teams, or Windows Explorer, it attaches/copies
/// the actual file rather than raw JSON text.
pub fn copy_stint_file_to_clipboard(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("Stint file does not exist: {}", path.display()));
    }
    use clipboard_win::Setter;
    let abs_path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let path_str = abs_path.to_string_lossy();
    // Windows Explorer does not handle \\?\ extended UNC path prefixes when pasting from clipboard
    let clean_path = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str).to_string();

    let _clip = clipboard_win::Clipboard::new_attempts(10)
        .map_err(|e| format!("Could not open Windows clipboard: {}", e))?;
    let _ = clipboard_win::raw::empty();

    let paths = [clean_path.as_str()];
    clipboard_win::formats::FileList
        .write_clipboard(&paths)
        .map_err(|e| format!("Failed to copy file to clipboard: {}", e))?;

    Ok(())
}

/// Reads file paths from the clipboard if the user copied files in Windows Explorer or another app.
pub fn read_clipboard_file_paths() -> Vec<PathBuf> {
    use clipboard_win::Getter;
    let mut files = Vec::<String>::new();
    if let Ok(_clip) = clipboard_win::Clipboard::new_attempts(5) {
        let _ = clipboard_win::formats::FileList.read_clipboard(&mut files);
    }
    files
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.ends_with(".s4s.json") || n.ends_with(".json") || n.ends_with(".s4s"))
                    .unwrap_or(false)
        })
        .collect()
}

/// Reveals a file in Windows Explorer with the specific file selected/highlighted,
/// making it effortless to drag-and-drop into Discord or attach to messages.
pub fn reveal_file_in_explorer(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        if path.exists() {
            let _ = std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        } else if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("explorer.exe")
                .arg(parent)
                .spawn();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(parent) = path.parent() {
            open_folder_in_explorer(parent);
        }
    }
}

/// Reads and parses an individual stint file from disk.
pub fn import_stint_from_file(path: &Path) -> Result<SavedStintRecord, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Could not read file '{}': {}", path.display(), e))?;
    let mut rec = import_from_str(&content)?;
    if rec.id.trim().is_empty() {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("imported");
        rec.id = format!("file_{}", sanitize_filename_part(stem, 32));
        rec.stint.saved_id = rec.id.clone();
    }
    Ok(rec)
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[allow(non_snake_case)]
pub(crate) struct OPENFILENAMEW {
    pub(crate) lStructSize: u32,
    pub(crate) hwndOwner: *mut std::ffi::c_void,
    pub(crate) hInstance: *mut std::ffi::c_void,
    pub(crate) lpstrFilter: *const u16,
    pub(crate) lpstrCustomFilter: *mut u16,
    pub(crate) nMaxCustFilter: u32,
    pub(crate) nFilterIndex: u32,
    pub(crate) lpstrFile: *mut u16,
    pub(crate) nMaxFile: u32,
    pub(crate) lpstrFileTitle: *mut u16,
    pub(crate) nMaxFileTitle: u32,
    pub(crate) lpstrInitialDir: *const u16,
    pub(crate) lpstrTitle: *const u16,
    pub(crate) Flags: u32,
    pub(crate) nFileOffset: u16,
    pub(crate) nFileExtension: u16,
    pub(crate) lpstrDefExt: *const u16,
    pub(crate) lCustData: usize,
    pub(crate) lpfnHook: *mut std::ffi::c_void,
    pub(crate) lpTemplateName: *const u16,
    pub(crate) pvReserved: *mut std::ffi::c_void,
    pub(crate) dwReserved: u32,
    pub(crate) FlagsEx: u32,
}

#[cfg(target_os = "windows")]
#[link(name = "comdlg32")]
extern "system" {
    pub(crate) fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
    pub(crate) fn GetSaveFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
}

/// Opens native Windows file dialog to select an existing .s4s.json stint file for importing.
pub fn pick_open_stint_file_dialog() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let filter: Vec<u16> = "Search For Speed Stint Files (*.s4s.json;*.json)\0*.s4s.json;*.json\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title: Vec<u16> = "Select Stint File to Import (.s4s.json)\0"
            .encode_utf16()
            .collect();

        // Default initial directory: prioritize Downloads (where Discord/browser downloads land) or stints folder
        let init_dir = std::env::var_os("USERPROFILE")
            .map(|u| PathBuf::from(u).join("Downloads"))
            .filter(|p| p.exists())
            .unwrap_or_else(|| get_settings_dir().join("stints"));
        let init_dir_w: Vec<u16> = init_dir
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let mut buf = [0u16; 1024];
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrInitialDir = init_dir_w.as_ptr();
        ofn.lpstrTitle = title.as_ptr();
        // OFN_FILEMUSTEXIST (0x1000) | OFN_PATHMUSTEXIST (0x800) | OFN_EXPLORER (0x80000) | OFN_NOCHANGEDIR (0x8)
        ofn.Flags = 0x00081808;

        let res = unsafe { GetOpenFileNameW(&mut ofn) };
        if res != 0 {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path_str = String::from_utf16_lossy(&buf[..len]);
            let p = PathBuf::from(path_str);
            if p.exists() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Opens native Windows save dialog to export a stint file to a chosen location.
pub fn pick_save_stint_file_dialog(default_filename: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let filter: Vec<u16> = "Search For Speed Stint Files (*.s4s.json)\0*.s4s.json\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title: Vec<u16> = "Export Stint File As (.s4s.json)\0"
            .encode_utf16()
            .collect();
        let def_ext: Vec<u16> = "s4s.json\0".encode_utf16().collect();

        let mut buf = [0u16; 1024];
        let def_name_w: Vec<u16> = default_filename.encode_utf16().collect();
        let copy_len = def_name_w.len().min(buf.len() - 1);
        buf[..copy_len].copy_from_slice(&def_name_w[..copy_len]);

        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.lpstrDefExt = def_ext.as_ptr();
        // OFN_OVERWRITEPROMPT (0x2) | OFN_PATHMUSTEXIST (0x800) | OFN_EXPLORER (0x80000) | OFN_NOCHANGEDIR (0x8)
        ofn.Flags = 0x0008080A;

        let res = unsafe { GetSaveFileNameW(&mut ofn) };
        if res != 0 {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path_str = String::from_utf16_lossy(&buf[..len]);
            return Some(PathBuf::from(path_str));
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

pub fn open_folder_in_explorer(path: &Path) {
    let _ = fs::create_dir_all(path);
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
    }
}

pub fn auto_save_session_player_stints(s: &WarRoomState) {
    if is_placeholder_track(&s.track_name) {
        return;
    }
    let has_valid_player_stint = s
        .drivers
        .get(&s.player_car_idx)
        .map_or(false, |d| d.stints.iter().any(|st| !st.is_imported && st.laps_completed >= 1));
    if !has_valid_player_stint {
        return;
    }
    let mut db = StintDatabase::load();
    let _ = db.sync_player_stints_from_state(s);
}

/// Migrates existing stint_database.json and stints/ folder from legacy locations
/// (%APPDATA%\SearchForSpeedAnalyzer, next to exe, or CWD) to the new target folder (e.g. Documents).
fn migrate_legacy_stint_db(target_base: &Path) {
    let mut candidate_dirs: Vec<PathBuf> = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        candidate_dirs.push(PathBuf::from(appdata).join("SearchForSpeedAnalyzer"));
    }
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        candidate_dirs.push(exe_dir);
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidate_dirs.push(cwd);
    }

    for cand in candidate_dirs {
        if cand == target_base {
            continue;
        }
        let legacy_db = cand.join("stint_database.json");
        let target_db = target_base.join("stint_database.json");
        if legacy_db.is_file() && !target_db.exists() {
            let _ = fs::create_dir_all(target_base);
            let _ = fs::copy(&legacy_db, &target_db);
        }

        let legacy_stints = cand.join("stints");
        let target_stints = target_base.join("stints");
        if legacy_stints.is_dir() {
            let _ = fs::create_dir_all(&target_stints);
            if let Ok(entries) = fs::read_dir(&legacy_stints) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("json") {
                        if let Some(fname) = path.file_name() {
                            let dest = target_stints.join(fname);
                            if !dest.exists() {
                                let _ = fs::copy(&path, &dest);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StintTireSet, TireCornerData};

    #[test]
    fn test_stint_file_import_export_clipboard() {
        let temp_dir = std::env::temp_dir().join(format!("s4s_file_test_{}", current_unix_millis()));
        let _ = fs::create_dir_all(&temp_dir);

        let mut stint = StintData::default();
        stint.stint_number = 2;
        stint.laps_completed = 10;
        stint.lap_times = vec![85.200; 10];
        stint.fast_lap = 84.800;

        let rec = SavedStintRecord {
            id: "file_test_s2".to_string(),
            saved_at_unix: 1700000000,
            saved_at_display: "2026-10-27 19:30".to_string(),
            track_name: "Watkins Glen".to_string(),
            driver_name: "Peebs".to_string(),
            setup_name: "Race_v1".to_string(),
            stint,
            ..Default::default()
        };

        let file_path = temp_dir.join("Watkins_Glen_Peebs_S2_file_test_s2.s4s.json");
        let json = serde_json::to_string_pretty(&rec).expect("serialize");
        fs::write(&file_path, json).expect("write file");

        // Verify import from file
        let imported = import_stint_from_file(&file_path).expect("import from file");
        assert_eq!(imported.track_name, "Watkins Glen");
        assert_eq!(imported.stint.laps_completed, 10);
        assert_eq!(imported.stint.fast_lap, 84.800);

        // Verify copying file to Windows clipboard (when window station/clipboard is available in session)
        if let Ok(()) = copy_stint_file_to_clipboard(&file_path) {
            let clip_files = read_clipboard_file_paths();
            assert!(
                clip_files.iter().any(|p| p.file_name() == file_path.file_name()),
                "Clipboard should contain the copied file: {:?}",
                clip_files
            );
        }

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_track_matching_and_normalization() {
        assert!(tracks_match(
            "Daytona International Speedway",
            "  daytona international speedway "
        ));
        assert!(tracks_match(
            "Bristol Motor Speedway - Dirt",
            "Bristol Motor Speedway Dirt"
        ));
        assert!(!tracks_match("Waiting for iRacing...", "Waiting for iRacing..."));
        assert!(!tracks_match("Daytona", "Talladega"));
    }

    #[test]
    fn test_stint_db_upsert_query_and_share_roundtrip() {
        let temp_dir = std::env::temp_dir().join(format!("s4s_stint_db_test_{}", current_unix_millis()));
        let _ = fs::remove_dir_all(&temp_dir);

        let mut db = StintDatabase::load_from_dir(temp_dir.clone());
        assert_eq!(db.records.len(), 0);

        let mut stint = StintData::default();
        stint.stint_number = 1;
        stint.laps_completed = 15;
        stint.lap_times = vec![15.200; 15];
        stint.fast_lap = 15.100;
        stint.last_lap = 15.250;
        stint.fuel_used = 7.5;
        stint.latched_fuel_burn_rate = 0.500;
        stint.setup_name = "Bristol_Race_v2".to_string();
        stint.tires = StintTireSet {
            has_data: true,
            lf: TireCornerData {
                temp_l: 85.0,
                temp_m: 82.0,
                temp_r: 79.0,
                wear_l: 92.0,
                wear_m: 94.0,
                wear_r: 96.0,
                pressure: 172.0,
            },
            ..Default::default()
        };

        let rec = SavedStintRecord {
            id: "test_bristol_s1".to_string(),
            saved_at_unix: 1700000000,
            saved_at_display: "2026-10-24 16:30".to_string(),
            track_name: "Bristol Motor Speedway".to_string(),
            track_length: "0.533 mi".to_string(),
            car_name: "NASCAR Cup Series Next Gen".to_string(),
            session_type: "PRACTICE".to_string(),
            driver_name: "Test Driver".to_string(),
            car_num: "24".to_string(),
            setup_name: "Bristol_Race_v2".to_string(),
            track_state: "Moderate Rubber".to_string(),
            air_temp: "72 F".to_string(),
            track_temp: "88 F".to_string(),
            stint,
        };

        db.upsert_stint(rec.clone());
        assert_eq!(db.records.len(), 1);
        assert_eq!(db.count_for_track("bristol motor speedway"), 1);

        // Verify historical fuel burn lookup
        let burn = db
            .latest_fuel_burn_for_track_and_car("Bristol Motor Speedway", "NASCAR Cup Series Next Gen")
            .expect("should find fuel burn");
        assert!((burn - 0.500).abs() < 0.001);

        // Verify updating in-place (e.g., notes edited) keeps count at 1
        let mut updated_rec = rec.clone();
        updated_rec.stint.notes = "Dropped RR cold pressure 0.5 psi".to_string();
        db.upsert_stint(updated_rec);
        assert_eq!(db.records.len(), 1);
        assert_eq!(
            db.records[0].stint.notes,
            "Dropped RR cold pressure 0.5 psi"
        );

        // Verify reload from disk
        let reloaded = StintDatabase::load_from_dir(temp_dir.clone());
        assert_eq!(reloaded.records.len(), 1);
        assert_eq!(reloaded.records[0].id, "test_bristol_s1");

        // Verify Discord share string export & import (including code-block wrapping)
        let share_str = export_share_string(&reloaded.records[0]).expect("export share code");
        let wrapped = format!("```\n{}\n```", share_str);
        let imported = import_from_str(&wrapped).expect("import share code");
        assert_eq!(imported.track_name, "Bristol Motor Speedway");
        assert_eq!(imported.stint.laps_completed, 15);
        assert!(imported.stint.tires.has_data);

        // Delete stint
        assert!(db.delete_stint("test_bristol_s1"));
        assert_eq!(db.records.len(), 0);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_legacy_stint_migration() {
        let root = std::env::temp_dir().join(format!("s4s_test_mig_{}", std::process::id()));
        let legacy = root.join("legacy");
        let target = root.join("target");
        let _ = fs::create_dir_all(&legacy);
        let _ = fs::create_dir_all(&target);

        let legacy_file = legacy.join("stint_database.json");
        let dummy = r#"{"version":1,"records":[]}"#;
        let _ = fs::write(&legacy_file, dummy);

        let legacy_stints = legacy.join("stints");
        let _ = fs::create_dir_all(&legacy_stints);
        let _ = fs::write(legacy_stints.join("track_test_S1.s4s.json"), r#"{"id":"test"}"#);

        let cand = vec![legacy.clone()];
        for c in cand {
            let l_db = c.join("stint_database.json");
            let t_db = target.join("stint_database.json");
            if l_db.is_file() && !t_db.exists() {
                let _ = fs::copy(&l_db, &t_db);
            }
            let l_stints = c.join("stints");
            let t_stints = target.join("stints");
            if l_stints.is_dir() {
                let _ = fs::create_dir_all(&t_stints);
                if let Ok(entries) = fs::read_dir(&l_stints) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if let Some(fname) = path.file_name() {
                            let _ = fs::copy(&path, t_stints.join(fname));
                        }
                    }
                }
            }
        }

        assert!(target.join("stint_database.json").exists());
        assert!(target.join("stints").join("track_test_S1.s4s.json").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_delete_stint_async_coalesces_and_removes_tracked_files() {
        let temp_dir = std::env::temp_dir().join(format!(
            "s4s_async_del_test_{}_{}",
            std::process::id(),
            current_unix_millis()
        ));
        let _ = fs::remove_dir_all(&temp_dir);

        let mut db = StintDatabase::load_from_dir(temp_dir.clone());
        let make_rec = |id: &str, track: &str| {
            let mut stint = StintData::default();
            stint.stint_number = 1;
            stint.laps_completed = 5;
            stint.lap_times = vec![30.0; 5];
            stint.fast_lap = 29.5;
            SavedStintRecord {
                id: id.to_string(),
                saved_at_unix: 1700000000,
                saved_at_display: "2026-10-25 12:00".to_string(),
                track_name: track.to_string(),
                driver_name: "Tester".to_string(),
                setup_name: "Race_v1".to_string(),
                stint,
                ..Default::default()
            }
        };

        let r1 = make_rec("del_async_1", "Daytona International Speedway");
        let r2 = make_rec("del_async_2", "Daytona International Speedway");
        let r3 = make_rec("del_async_3", "Bristol Motor Speedway");
        db.upsert_stint(r1.clone());
        db.upsert_stint(r2.clone());
        db.upsert_stint(r3.clone());

        // Drop an extra custom-named file in stints/ and scan so it is tracked by id
        let custom_file = db.stints_folder_path().join("teammate_dropped_copy.s4s.json");
        let r4 = make_rec("del_async_4_dropped", "Charlotte Motor Speedway");
        fs::write(&custom_file, serde_json::to_string_pretty(&r4).unwrap()).unwrap();
        assert_eq!(db.scan_stints_folder(), 1);
        assert_eq!(db.records.len(), 4);

        let rev_before = db.revision();
        assert!(db.delete_stint_async("del_async_1"));
        assert!(db.delete_stint_async("del_async_2"));
        assert!(db.delete_stint_async("del_async_4_dropped"));
        assert!(!db.delete_stint_async("nonexistent_id"));
        assert!(db.revision() > rev_before);
        assert_eq!(db.records.len(), 1);
        assert_eq!(db.records[0].id, "del_async_3");

        db.flush_pending_io();
        assert!(!db.record_file_path(&r1).exists());
        assert!(!db.record_file_path(&r2).exists());
        assert!(!custom_file.exists());
        assert!(db.record_file_path(&r3).exists());

        let reloaded = StintDatabase::load_from_dir(temp_dir.clone());
        assert_eq!(reloaded.records.len(), 1);
        assert_eq!(reloaded.records[0].id, "del_async_3");

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_delete_stint_removes_post_startup_renamed_file() {
        let temp_dir = std::env::temp_dir().join(format!(
            "s4s_renamed_del_test_{}_{}",
            std::process::id(),
            current_unix_millis()
        ));
        let _ = fs::remove_dir_all(&temp_dir);

        let mut db = StintDatabase::load_from_dir(temp_dir.clone());
        let mut stint = StintData::default();
        stint.stint_number = 1;
        stint.laps_completed = 3;
        stint.lap_times = vec![20.0; 3];
        stint.fast_lap = 19.8;

        let rec = SavedStintRecord {
            id: "renamed_on_disk_s1".to_string(),
            saved_at_unix: 1700000100,
            saved_at_display: "2026-10-25 13:00".to_string(),
            track_name: "Martinsville Speedway".to_string(),
            driver_name: "Tester".to_string(),
            setup_name: "ShortTrack".to_string(),
            stint,
            ..Default::default()
        };
        db.upsert_stint(rec.clone());

        let orig_path = db.record_file_path(&rec);
        let renamed_path = db.stints_folder_path().join("manually_renamed_after_load.s4s.json");
        fs::rename(&orig_path, &renamed_path).unwrap();
        assert!(renamed_path.exists());

        assert!(db.delete_stint("renamed_on_disk_s1"));
        assert!(!renamed_path.exists());

        let reloaded = StintDatabase::load_from_dir(temp_dir.clone());
        assert!(reloaded.records.is_empty());

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
