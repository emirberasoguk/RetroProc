use crate::cpu::Cpu8086;
use crate::types::{flag_masks, CursorPos};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

pub mod dos_err {
    pub const INVALID_FUNCTION: u16 = 0x01;
    pub const FILE_NOT_FOUND: u16 = 0x02;
    pub const PATH_NOT_FOUND: u16 = 0x03;
    pub const TOO_MANY_HANDLES: u16 = 0x04;
    pub const ACCESS_DENIED: u16 = 0x05;
    pub const INVALID_HANDLE: u16 = 0x06;
    pub const NO_MORE_FILES: u16 = 0x12;
}

pub mod dos_attr {
    pub const READONLY: u8 = 0x01;
    pub const HIDDEN: u8 = 0x02;
    pub const SYSTEM: u8 = 0x04;
    pub const VOLUME_ID: u8 = 0x08;
    pub const DIRECTORY: u8 = 0x10;
    pub const ARCHIVE: u8 = 0x20;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterruptOutcome {
    Continue,
    Halt,
    WaitingKey,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VDriveFile {
    pub path: String,
    pub data: Vec<u8>,
    pub attrs: u8,
    pub mtime: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OpenHandle {
    drive: usize,
    path: String,
    pos: usize,
    mode: u8, // 0=R, 1=W, 2=RW
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchEntry {
    pub name: String,
    pub attrs: u8,
    pub size: usize,
    pub mtime: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SearchState {
    drive: usize,
    dir_path: String,
    pattern: String,
    attr_mask: u16,
    matches: Vec<SearchEntry>,
    index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VDriveSnapshot {
    current_drive: usize,
    cwds: [String; 6],
    dirs: [Vec<String>; 6],
    files: Vec<(usize, VDriveFile)>,
    handles: Vec<(u16, OpenHandle)>,
    search_states: Vec<(u16, SearchState)>,
    next_search_id: u16,
}

const MAX_HANDLES: u16 = 64;
const FIRST_USER_HANDLE: u16 = 5;

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Pure-std Gregorian civil date/time (UTC) from Unix milliseconds.
struct CivilDateTime {
    year: i32,
    month: u8,     // 1..=12
    day: u8,       // 1..=31
    dow: u8,       // 0=Sunday..6=Saturday
    hour: u8,      // 0..=23
    minute: u8,    // 0..=59
    second: u8,    // 0..=59
    millis: u16,   // 0..=999
}

fn unix_ms_to_civil(ms: u64) -> CivilDateTime {
    let millis = (ms % 1000) as u16;
    let total_secs = ms / 1000;
    let second = (total_secs % 60) as u8;
    let total_mins = total_secs / 60;
    let minute = (total_mins % 60) as u8;
    let total_hours = total_mins / 60;
    let hour = (total_hours % 24) as u8;
    let days = (total_hours / 24) as i64;

    // 1970-01-01 was Thursday (4)
    let dow = ((days + 4).rem_euclid(7)) as u8;

    // Howard Hinnant civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;

    CivilDateTime {
        year,
        month: m as u8,
        day: d as u8,
        dow,
        hour,
        minute,
        second,
        millis,
    }
}

fn civil_to_unix_ms(year: i32, month: u8, day: u8, hour: u8, min: u8, sec: u8) -> u64 {
    let m = month.clamp(1, 12) as i64;
    let d = day.clamp(1, 31) as i64;
    let y = (year as i64) - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = (if m > 2 { m - 3 } else { m + 9 }) as u64;
    let doy = (153 * mp + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    let secs = days * 86_400 + (hour as i64) * 3600 + (min as i64) * 60 + (sec as i64);
    if secs <= 0 {
        0
    } else {
        (secs as u64) * 1000
    }
}

fn pack_dos_time_date(mtime_ms: u64) -> (u16, u16) {
    let dt = unix_ms_to_civil(mtime_ms);
    let time = (((dt.hour as u16) & 0x1F) << 11)
        | (((dt.minute as u16) & 0x3F) << 5)
        | (((dt.second as u16) / 2) & 0x1F);
    let yr = dt.year.max(1980) - 1980;
    let date = (((yr as u16) & 0x7F) << 9)
        | (((dt.month as u16) & 0x0F) << 5)
        | ((dt.day as u16) & 0x1F);
    (time, date)
}

/// Case-insensitive DOS wildcard matcher supporting '*' and '?'.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<u8> = pattern.bytes().map(|b| b.to_ascii_uppercase()).collect();
    let t: Vec<u8> = text.bytes().map(|b| b.to_ascii_uppercase()).collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Debug, Clone)]
pub struct VirtualDrive {
    pub current_drive: usize, // 2 = 'C'
    pub cwds: [String; 6],    // A..F (0..5)
    dirs: [BTreeSet<String>; 6],
    files: [BTreeMap<String, VDriveFile>; 6],
    handles: BTreeMap<u16, OpenHandle>,
    search_states: BTreeMap<u16, SearchState>,
    next_search_id: u16,
}

impl Default for VirtualDrive {
    fn default() -> Self {
        Self::new()
    }
}

impl VirtualDrive {
    pub fn new() -> Self {
        let mut vd = Self {
            current_drive: 2,
            cwds: Default::default(),
            dirs: Default::default(),
            files: Default::default(),
            handles: BTreeMap::new(),
            search_states: BTreeMap::new(),
            next_search_id: 1,
        };
        for d in &mut vd.dirs {
            d.insert(String::new());
        }
        vd
    }

    pub fn reset(&mut self) {
        self.current_drive = 2;
        self.cwds = Default::default();
        self.dirs = Default::default();
        for d in &mut self.dirs {
            d.insert(String::new());
        }
        self.files = Default::default();
        self.handles.clear();
        self.search_states.clear();
        self.next_search_id = 1;
    }

    pub fn seed_file(&mut self, drive: usize, path: &str, data: &[u8], attrs: u8) {
        let d = drive.min(5);
        let resolved = self.resolve_path(d, path);
        let norm = resolved.rel_path;
        let parts: Vec<&str> = norm.split('\\').collect();
        for i in 1..parts.len() {
            self.dirs[d].insert(parts[..i].join("\\"));
        }
        self.files[d].insert(
            norm.clone(),
            VDriveFile {
                path: norm,
                data: data.to_vec(),
                attrs,
                mtime: now_millis(),
            },
        );
    }

    pub fn list_files(&self, drive: Option<usize>) -> Vec<VDriveFile> {
        let d = drive.unwrap_or(self.current_drive).min(5);
        self.files[d].values().cloned().collect()
    }

    pub fn get_file(&self, drive: usize, path: &str) -> Option<&VDriveFile> {
        let r = self.resolve_path(drive.min(5), path);
        self.files[r.drive].get(&r.rel_path)
    }

    pub fn open_handles_summary(&self) -> Vec<(u16, String, usize, u8)> {
        self.handles
            .iter()
            .map(|(&h, oh)| {
                let drive_ch = (b'A' + (oh.drive as u8).min(5)) as char;
                (h, format!("{}:\\{}", drive_ch, oh.path), oh.pos, oh.mode)
            })
            .collect()
    }

    pub fn clone_state(&self) -> VDriveSnapshot {
        let mut files = Vec::new();
        for d in 0..6 {
            for f in self.files[d].values() {
                files.push((d, f.clone()));
            }
        }
        let dirs: [Vec<String>; 6] = std::array::from_fn(|i| self.dirs[i].iter().cloned().collect());
        VDriveSnapshot {
            current_drive: self.current_drive,
            cwds: self.cwds.clone(),
            dirs,
            files,
            handles: self.handles.iter().map(|(&k, v)| (k, v.clone())).collect(),
            search_states: self.search_states.iter().map(|(&k, v)| (k, v.clone())).collect(),
            next_search_id: self.next_search_id,
        }
    }

    pub fn restore_state(&mut self, snap: &VDriveSnapshot) {
        self.current_drive = snap.current_drive;
        self.cwds = snap.cwds.clone();
        self.dirs = std::array::from_fn(|i| snap.dirs[i].iter().cloned().collect());
        self.files = Default::default();
        for (d, f) in &snap.files {
            if *d < 6 {
                self.files[*d].insert(f.path.clone(), f.clone());
            }
        }
        self.handles = snap.handles.iter().cloned().collect();
        self.search_states = snap.search_states.iter().cloned().collect();
        self.next_search_id = snap.next_search_id;
    }

    fn resolve_path(&self, default_drive: usize, raw_path: &str) -> ResolvedPath {
        let mut p = raw_path.trim().replace('/', "\\");
        let mut drive = default_drive.min(5);
        let bytes = p.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' {
            let code = bytes[0].to_ascii_uppercase();
            if !(b'A'..=b'F').contains(&code) {
                return ResolvedPath {
                    drive: 0,
                    rel_path: String::new(),
                    valid_drive: false,
                };
            }
            drive = (code - b'A') as usize;
            p = p[2..].to_string();
        }

        let is_abs = p.starts_with('\\');
        let mut out: Vec<String> = if is_abs || self.cwds[drive].is_empty() {
            Vec::new()
        } else {
            self.cwds[drive]
                .split('\\')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect()
        };

        for seg in p.split('\\').filter(|s| !s.is_empty()) {
            if seg == "." {
                continue;
            }
            if seg == ".." {
                out.pop();
            } else {
                out.push(seg.to_ascii_uppercase());
            }
        }

        ResolvedPath {
            drive,
            rel_path: out.join("\\"),
            valid_drive: true,
        }
    }

    fn parent_dir(rel_path: &str) -> &str {
        match rel_path.rfind('\\') {
            Some(idx) => &rel_path[..idx],
            None => "",
        }
    }

    fn base_name(rel_path: &str) -> &str {
        match rel_path.rfind('\\') {
            Some(idx) => &rel_path[idx + 1..],
            None => rel_path,
        }
    }

    fn alloc_handle(&self) -> Option<u16> {
        for fd in FIRST_USER_HANDLE..MAX_HANDLES {
            if !self.handles.contains_key(&fd) {
                return Some(fd);
            }
        }
        None
    }

    pub fn select_drive(&mut self, drive: u8) -> u8 {
        if drive <= 5 {
            self.current_drive = drive as usize;
        }
        6 // A..F logical drives
    }

    pub fn get_current_drive(&self) -> u8 {
        self.current_drive as u8
    }

    pub fn get_cwd(&self, drive_arg: u8) -> Result<String, u16> {
        let d = if drive_arg == 0 {
            self.current_drive
        } else {
            let idx = (drive_arg - 1) as usize;
            if idx > 5 {
                return Err(dos_err::PATH_NOT_FOUND);
            }
            idx
        };
        Ok(self.cwds[d].clone())
    }

    pub fn mkdir(&mut self, raw_path: &str) -> Result<(), u16> {
        let r = self.resolve_path(self.current_drive, raw_path);
        if !r.valid_drive || r.rel_path.is_empty() {
            return Err(dos_err::ACCESS_DENIED);
        }
        let parent = Self::parent_dir(&r.rel_path);
        if !self.dirs[r.drive].contains(parent) {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        if self.dirs[r.drive].contains(&r.rel_path) || self.files[r.drive].contains_key(&r.rel_path) {
            return Err(dos_err::ACCESS_DENIED);
        }
        self.dirs[r.drive].insert(r.rel_path);
        Ok(())
    }

    pub fn rmdir(&mut self, raw_path: &str) -> Result<(), u16> {
        let r = self.resolve_path(self.current_drive, raw_path);
        if !r.valid_drive || r.rel_path.is_empty() {
            return Err(dos_err::ACCESS_DENIED);
        }
        if !self.dirs[r.drive].contains(&r.rel_path) {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        let prefix = format!("{}\\", r.rel_path);
        if self.cwds[r.drive] == r.rel_path || self.cwds[r.drive].starts_with(&prefix) {
            return Err(dos_err::ACCESS_DENIED);
        }
        if self.dirs[r.drive].iter().any(|d| d.starts_with(&prefix))
            || self.files[r.drive].keys().any(|f| f.starts_with(&prefix))
        {
            return Err(dos_err::ACCESS_DENIED);
        }
        self.dirs[r.drive].remove(&r.rel_path);
        Ok(())
    }

    pub fn chdir(&mut self, raw_path: &str) -> Result<(), u16> {
        let r = self.resolve_path(self.current_drive, raw_path);
        if !r.valid_drive || !self.dirs[r.drive].contains(&r.rel_path) {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        self.cwds[r.drive] = r.rel_path;
        Ok(())
    }

    pub fn create_file(&mut self, raw_path: &str, attrs: u16) -> Result<u16, u16> {
        let r = self.resolve_path(self.current_drive, raw_path);
        if !r.valid_drive || r.rel_path.is_empty() {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        let parent = Self::parent_dir(&r.rel_path);
        if !self.dirs[r.drive].contains(parent) {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        if self.dirs[r.drive].contains(&r.rel_path) {
            return Err(dos_err::ACCESS_DENIED);
        }
        let fd = self.alloc_handle().ok_or(dos_err::TOO_MANY_HANDLES)?;
        self.files[r.drive].insert(
            r.rel_path.clone(),
            VDriveFile {
                path: r.rel_path.clone(),
                data: Vec::new(),
                attrs: (attrs & 0x3F) as u8,
                mtime: now_millis(),
            },
        );
        self.handles.insert(
            fd,
            OpenHandle {
                drive: r.drive,
                path: r.rel_path,
                pos: 0,
                mode: 2,
            },
        );
        Ok(fd)
    }

    pub fn open_file(&mut self, raw_path: &str, access_mode: u8) -> Result<u16, u16> {
        let r = self.resolve_path(self.current_drive, raw_path);
        if !r.valid_drive || r.rel_path.is_empty() {
            return Err(dos_err::FILE_NOT_FOUND);
        }
        let parent = Self::parent_dir(&r.rel_path);
        if !self.dirs[r.drive].contains(parent) {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        let file = self.files[r.drive]
            .get(&r.rel_path)
            .ok_or(dos_err::FILE_NOT_FOUND)?;
        let mode = access_mode & 3;
        if (mode == 1 || mode == 2) && (file.attrs & dos_attr::READONLY) != 0 {
            return Err(dos_err::ACCESS_DENIED);
        }
        let fd = self.alloc_handle().ok_or(dos_err::TOO_MANY_HANDLES)?;
        self.handles.insert(
            fd,
            OpenHandle {
                drive: r.drive,
                path: r.rel_path,
                pos: 0,
                mode,
            },
        );
        Ok(fd)
    }

    pub fn close_file(&mut self, fd: u16) -> Result<(), u16> {
        if self.handles.remove(&fd).is_none() {
            return Err(dos_err::INVALID_HANDLE);
        }
        Ok(())
    }

    pub fn read_file(&mut self, fd: u16, count: usize) -> Result<Vec<u8>, u16> {
        let h = self.handles.get_mut(&fd).ok_or(dos_err::INVALID_HANDLE)?;
        if h.mode == 1 {
            return Err(dos_err::ACCESS_DENIED);
        }
        let f = self.files[h.drive]
            .get(&h.path)
            .ok_or(dos_err::FILE_NOT_FOUND)?;
        let avail = f.data.len().saturating_sub(h.pos);
        let n = count.min(avail);
        let slice = f.data[h.pos..h.pos + n].to_vec();
        h.pos += n;
        Ok(slice)
    }

    pub fn write_file(&mut self, fd: u16, bytes: &[u8]) -> Result<usize, u16> {
        let h = self.handles.get_mut(&fd).ok_or(dos_err::INVALID_HANDLE)?;
        if h.mode == 0 {
            return Err(dos_err::ACCESS_DENIED);
        }
        let f = self.files[h.drive]
            .get_mut(&h.path)
            .ok_or(dos_err::FILE_NOT_FOUND)?;
        if (f.attrs & dos_attr::READONLY) != 0 {
            return Err(dos_err::ACCESS_DENIED);
        }
        let end_pos = h.pos + bytes.len();
        if end_pos > f.data.len() {
            f.data.resize(end_pos, 0);
        }
        f.data[h.pos..end_pos].copy_from_slice(bytes);
        h.pos = end_pos;
        f.mtime = now_millis();
        Ok(bytes.len())
    }

    pub fn unlink(&mut self, raw_path: &str) -> Result<(), u16> {
        let r = self.resolve_path(self.current_drive, raw_path);
        if !r.valid_drive || r.rel_path.is_empty() {
            return Err(dos_err::FILE_NOT_FOUND);
        }
        let f = self.files[r.drive]
            .get(&r.rel_path)
            .ok_or(dos_err::FILE_NOT_FOUND)?;
        if (f.attrs & dos_attr::READONLY) != 0 {
            return Err(dos_err::ACCESS_DENIED);
        }
        self.files[r.drive].remove(&r.rel_path);
        Ok(())
    }

    pub fn seek(&mut self, fd: u16, origin: u8, offset_signed: i32) -> Result<u32, u16> {
        let h = self.handles.get_mut(&fd).ok_or(dos_err::INVALID_HANDLE)?;
        let f = self.files[h.drive]
            .get(&h.path)
            .ok_or(dos_err::FILE_NOT_FOUND)?;
        let next_pos: i64 = match origin {
            0 => offset_signed as i64,
            1 => (h.pos as i64) + (offset_signed as i64),
            2 => (f.data.len() as i64) + (offset_signed as i64),
            _ => return Err(dos_err::INVALID_FUNCTION),
        };
        let clamped = next_pos.max(0) as u32;
        h.pos = clamped as usize;
        Ok(clamped)
    }

    pub fn chmod(&mut self, raw_path: &str, set: bool, new_attrs: u16) -> Result<u8, u16> {
        let r = self.resolve_path(self.current_drive, raw_path);
        if !r.valid_drive || r.rel_path.is_empty() {
            return Err(dos_err::FILE_NOT_FOUND);
        }
        if let Some(f) = self.files[r.drive].get_mut(&r.rel_path) {
            if set {
                f.attrs = (new_attrs & 0x3F) as u8;
            }
            return Ok(f.attrs);
        }
        if self.dirs[r.drive].contains(&r.rel_path) {
            return Ok(dos_attr::DIRECTORY);
        }
        Err(dos_err::FILE_NOT_FOUND)
    }

    pub fn rename(&mut self, old_raw: &str, new_raw: &str) -> Result<(), u16> {
        let src = self.resolve_path(self.current_drive, old_raw);
        let dst = self.resolve_path(self.current_drive, new_raw);
        if !src.valid_drive || !dst.valid_drive || src.drive != dst.drive {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        if !self.files[src.drive].contains_key(&src.rel_path) {
            return Err(dos_err::FILE_NOT_FOUND);
        }
        let dst_parent = Self::parent_dir(&dst.rel_path);
        if !self.dirs[dst.drive].contains(dst_parent) {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        if self.files[dst.drive].contains_key(&dst.rel_path) {
            return Err(dos_err::ACCESS_DENIED);
        }
        if let Some(mut f) = self.files[src.drive].remove(&src.rel_path) {
            f.path = dst.rel_path.clone();
            self.files[dst.drive].insert(dst.rel_path.clone(), f);
            for h in self.handles.values_mut() {
                if h.drive == src.drive && h.path == src.rel_path {
                    h.path = dst.rel_path.clone();
                }
            }
        }
        Ok(())
    }

    pub fn get_set_file_time(
        &mut self,
        fd: u16,
        set: bool,
        dos_time: u16,
        dos_date: u16,
    ) -> Result<(u16, u16), u16> {
        let h = self.handles.get(&fd).ok_or(dos_err::INVALID_HANDLE)?;
        let f = self.files[h.drive]
            .get_mut(&h.path)
            .ok_or(dos_err::FILE_NOT_FOUND)?;
        if set {
            let sec = ((dos_time & 0x1F) * 2) as u8;
            let min = ((dos_time >> 5) & 0x3F) as u8;
            let hr = ((dos_time >> 11) & 0x1F) as u8;
            let day = (dos_date & 0x1F).max(1) as u8;
            let mon = ((dos_date >> 5) & 0x0F).max(1) as u8;
            let yr = (((dos_date >> 9) & 0x7F) as i32) + 1980;
            f.mtime = civil_to_unix_ms(yr, mon, day, hr, min, sec);
            return Ok((dos_time, dos_date));
        }
        Ok(pack_dos_time_date(f.mtime))
    }

    pub fn find_first(
        &mut self,
        raw_pattern: &str,
        attr_mask: u16,
    ) -> Result<(u16, SearchEntry), u16> {
        let r = self.resolve_path(self.current_drive, raw_pattern);
        if !r.valid_drive {
            return Err(dos_err::PATH_NOT_FOUND);
        }
        let dir_path = Self::parent_dir(&r.rel_path).to_string();
        if !self.dirs[r.drive].contains(&dir_path) {
            return Err(dos_err::PATH_NOT_FOUND);
        }

        let base = Self::base_name(&r.rel_path);
        let pattern = if base.is_empty() { "*.*" } else { base }.to_string();
        let mut matches = Vec::new();

        if (attr_mask & (dos_attr::DIRECTORY as u16)) != 0 {
            let mtime = now_millis();
            for d in &self.dirs[r.drive] {
                if d.is_empty() || Self::parent_dir(d) != dir_path {
                    continue;
                }
                let name = Self::base_name(d);
                if wildcard_match(&pattern, name) {
                    matches.push(SearchEntry {
                        name: name.to_string(),
                        attrs: dos_attr::DIRECTORY,
                        size: 0,
                        mtime,
                    });
                }
            }
        }

        for f in self.files[r.drive].values() {
            if Self::parent_dir(&f.path) != dir_path {
                continue;
            }
            let req_hidden = (f.attrs & (dos_attr::HIDDEN | dos_attr::SYSTEM)) != 0;
            if req_hidden && (attr_mask & ((dos_attr::HIDDEN | dos_attr::SYSTEM) as u16)) == 0 {
                continue;
            }
            let name = Self::base_name(&f.path);
            if wildcard_match(&pattern, name) {
                matches.push(SearchEntry {
                    name: name.to_string(),
                    attrs: f.attrs,
                    size: f.data.len(),
                    mtime: f.mtime,
                });
            }
        }

        if matches.is_empty() {
            return Err(dos_err::NO_MORE_FILES);
        }

        let first = matches[0].clone();
        let search_key = self.next_search_id;
        self.next_search_id = self.next_search_id.wrapping_add(1).max(1);
        self.search_states.insert(
            search_key,
            SearchState {
                drive: r.drive,
                dir_path,
                pattern,
                attr_mask,
                matches,
                index: 1,
            },
        );
        Ok((search_key, first))
    }

    pub fn find_next(&mut self, search_key: u16) -> Result<SearchEntry, u16> {
        let s = self
            .search_states
            .get_mut(&search_key)
            .ok_or(dos_err::NO_MORE_FILES)?;
        if s.index >= s.matches.len() {
            return Err(dos_err::NO_MORE_FILES);
        }
        let entry = s.matches[s.index].clone();
        s.index += 1;
        Ok(entry)
    }
}

struct ResolvedPath {
    drive: usize,
    rel_path: String,
    valid_drive: bool,
}

// ============================================================================
// VirtualFloppy (1.44 MB 80x2x18x512)
// ============================================================================

#[derive(Debug, Clone)]
pub struct VirtualFloppy {
    pub data: Vec<u8>,
}

impl Default for VirtualFloppy {
    fn default() -> Self {
        Self::new()
    }
}

impl VirtualFloppy {
    pub const CYLS: usize = 80;
    pub const HEADS: usize = 2;
    pub const SECTORS: usize = 18;
    pub const SECTOR_SIZE: usize = 512;
    pub const TOTAL_BYTES: usize = 80 * 2 * 18 * 512; // 1,474,560

    pub fn new() -> Self {
        Self {
            data: vec![0u8; Self::TOTAL_BYTES],
        }
    }

    pub fn reset(&mut self) {
        self.data.fill(0);
    }

    pub fn chs_to_lba(&self, cyl: usize, head: usize, sector: usize) -> Option<usize> {
        if cyl >= Self::CYLS || head >= Self::HEADS || sector < 1 || sector > Self::SECTORS {
            return None;
        }
        Some((cyl * Self::HEADS + head) * Self::SECTORS + (sector - 1))
    }

    pub fn read_sectors(&self, cyl: usize, head: usize, sector: usize, count: usize) -> Option<Vec<u8>> {
        let lba = self.chs_to_lba(cyl, head, sector)?;
        let start = lba * Self::SECTOR_SIZE;
        let len = count * Self::SECTOR_SIZE;
        if start + len > self.data.len() {
            return None;
        }
        Some(self.data[start..start + len].to_vec())
    }

    pub fn write_sectors(&mut self, cyl: usize, head: usize, sector: usize, count: usize, src: &[u8]) -> bool {
        let Some(lba) = self.chs_to_lba(cyl, head, sector) else {
            return false;
        };
        let start = lba * Self::SECTOR_SIZE;
        let len = count * Self::SECTOR_SIZE;
        if start + len > self.data.len() || src.len() < len {
            return false;
        }
        self.data[start..start + len].copy_from_slice(&src[..len]);
        true
    }

    pub fn write_bin_chs(
        &mut self,
        cyl: usize,
        head: usize,
        sector: usize,
        bytes: &[u8],
    ) -> Result<usize, String> {
        let Some(start_lba) = self.chs_to_lba(cyl, head, sector) else {
            return Err(format!("Invalid CHS ({}, {}, {})", cyl, head, sector));
        };
        let start_byte = start_lba * Self::SECTOR_SIZE;
        if bytes.is_empty() {
            return Ok(0);
        }
        let sectors_needed = (bytes.len() + Self::SECTOR_SIZE - 1) / Self::SECTOR_SIZE;
        let total_write = sectors_needed * Self::SECTOR_SIZE;
        if start_byte + total_write > self.data.len() {
            return Err(format!(
                "Image ({} bytes) exceeds 1.44MB floppy capacity from LBA {}",
                bytes.len(),
                start_lba
            ));
        }
        self.data[start_byte..start_byte + total_write].fill(0);
        self.data[start_byte..start_byte + bytes.len()].copy_from_slice(bytes);
        Ok(sectors_needed)
    }

    pub fn load_from_file(&mut self, path: &std::path::Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| format!("read floppy image: {}", e))?;
        self.data.fill(0);
        let n = bytes.len().min(Self::TOTAL_BYTES);
        self.data[..n].copy_from_slice(&bytes[..n]);
        Ok(())
    }

    pub fn save_to_file(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("create floppy dir: {}", e))?;
        }
        std::fs::write(path, &self.data).map_err(|e| format!("write floppy image: {}", e))
    }
}

// ============================================================================
// Video, BDA, DTA & Interrupt Dispatch Helpers
// ============================================================================

#[inline]
fn set_cf(cpu: &mut Cpu8086, cf: bool) {
    if cf {
        cpu.regs.flags |= flag_masks::CF;
    } else {
        cpu.regs.flags &= !flag_masks::CF;
    }
}

#[inline]
fn set_zf(cpu: &mut Cpu8086, zf: bool) {
    if zf {
        cpu.regs.flags |= flag_masks::ZF;
    } else {
        cpu.regs.flags &= !flag_masks::ZF;
    }
}

fn read_asciiz(cpu: &Cpu8086, seg: u16, off: u16, max_len: usize) -> String {
    let mut out = String::new();
    for i in 0..max_len {
        let b = cpu.read_mem8(seg, off.wrapping_add(i as u16));
        if b == 0 {
            break;
        }
        out.push(b as char);
    }
    out
}

fn write_asciiz(cpu: &mut Cpu8086, seg: u16, off: u16, s: &str) {
    let bytes = s.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        cpu.write_mem8(seg, off.wrapping_add(i as u16), b);
    }
    cpu.write_mem8(seg, off.wrapping_add(bytes.len() as u16), 0);
}

fn sync_bda_video(cpu: &mut Cpu8086) {
    let mode = cpu.screen.mode;
    let cols = cpu.screen.cols;
    let rows = cpu.screen.rows;
    let active_page = cpu.screen.active_page & 7;
    let cursors = cpu.screen.cursors.clone();

    cpu.write_phys8(0x0449, mode);
    cpu.write_phys16(0x044A, cols);
    cpu.write_phys16(0x044E, (active_page as u16) * 0x1000);
    for p in 0..8usize {
        let c = cursors.get(p).copied().unwrap_or(CursorPos { row: 0, col: 0 });
        cpu.write_phys8(0x0450 + p * 2, c.col);
        cpu.write_phys8(0x0450 + p * 2 + 1, c.row);
    }
    cpu.write_phys8(0x0462, active_page);
    cpu.write_phys8(0x0484, rows.saturating_sub(1) as u8);
}

fn clear_all_text_vram(cpu: &mut Cpu8086, attr: u8) {
    let mut addr = 0xB8000usize;
    while addr < 0xC0000 {
        cpu.write_phys8(addr, 0x20);
        cpu.write_phys8(addr + 1, attr);
        addr += 2;
    }
    cpu.screen.text_version += 1;
}

#[allow(clippy::too_many_arguments)]
fn scroll_window(
    cpu: &mut Cpu8086,
    page: u8,
    up: bool,
    lines: u8,
    fill_attr: u8,
    top: u8,
    left: u8,
    bottom: u8,
    right: u8,
) {
    let cols = cpu.screen.cols as usize;
    let rows = cpu.screen.rows as usize;
    if cols == 0 || rows == 0 {
        return;
    }
    let r0 = (top as usize).min(rows - 1);
    let r1 = (bottom as usize).min(rows - 1).max(r0);
    let c0 = (left as usize).min(cols - 1);
    let c1 = (right as usize).min(cols - 1).max(c0);
    let base = 0xB8000 + ((page & 7) as usize) * 0x1000;
    let height = r1 - r0 + 1;
    let n = lines as usize;

    if n == 0 || n >= height {
        for r in r0..=r1 {
            for c in c0..=c1 {
                let p = base + (r * cols + c) * 2;
                cpu.write_phys8(p, 0x20);
                cpu.write_phys8(p + 1, fill_attr);
            }
        }
    } else if up {
        for r in r0..=(r1 - n) {
            for c in c0..=c1 {
                let dst = base + (r * cols + c) * 2;
                let src = base + ((r + n) * cols + c) * 2;
                let ch = cpu.ram[src];
                let at = cpu.ram[src + 1];
                cpu.write_phys8(dst, ch);
                cpu.write_phys8(dst + 1, at);
            }
        }
        for r in (r1 - n + 1)..=r1 {
            for c in c0..=c1 {
                let dst = base + (r * cols + c) * 2;
                cpu.write_phys8(dst, 0x20);
                cpu.write_phys8(dst + 1, fill_attr);
            }
        }
    } else {
        for r in ((r0 + n)..=r1).rev() {
            for c in c0..=c1 {
                let dst = base + (r * cols + c) * 2;
                let src = base + ((r - n) * cols + c) * 2;
                let ch = cpu.ram[src];
                let at = cpu.ram[src + 1];
                cpu.write_phys8(dst, ch);
                cpu.write_phys8(dst + 1, at);
            }
        }
        for r in r0..(r0 + n) {
            for c in c0..=c1 {
                let dst = base + (r * cols + c) * 2;
                cpu.write_phys8(dst, 0x20);
                cpu.write_phys8(dst + 1, fill_attr);
            }
        }
    }
    cpu.screen.text_version += 1;
}

pub fn teletype_char(cpu: &mut Cpu8086, ch: u8, page_opt: Option<u8>) {
    let p = (page_opt.unwrap_or(cpu.screen.active_page) & 7) as usize;
    while cpu.screen.cursors.len() <= p {
        cpu.screen.cursors.push(CursorPos { row: 0, col: 0 });
    }
    let cols = cpu.screen.cols;
    let rows = cpu.screen.rows;
    let base = 0xB8000 + p * 0x1000;

    match ch {
        0x07 => {
            cpu.trigger_beep();
        }
        0x08 => {
            let cur = &mut cpu.screen.cursors[p];
            if cur.col > 0 {
                cur.col -= 1;
            }
        }
        0x0A => {
            let mut row = cpu.screen.cursors[p].row as u16 + 1;
            if row >= rows {
                scroll_window(
                    cpu,
                    p as u8,
                    true,
                    1,
                    0x07,
                    0,
                    0,
                    rows.saturating_sub(1) as u8,
                    cols.saturating_sub(1) as u8,
                );
                row = rows.saturating_sub(1);
            }
            cpu.screen.cursors[p].row = row as u8;
            cpu.screen.stdout_log.push('\n');
        }
        0x0D => {
            cpu.screen.cursors[p].col = 0;
        }
        _ => {
            let row = cpu.screen.cursors[p].row as usize;
            let col = cpu.screen.cursors[p].col as usize;
            let addr = base + (row * (cols as usize) + col) * 2;
            cpu.write_phys8(addr, ch);
            if cpu.ram[addr + 1] == 0 {
                cpu.write_phys8(addr + 1, 0x07);
            }
            cpu.screen.stdout_log.push(ch as char);

            let mut next_col = col as u16 + 1;
            let mut next_row = row as u16;
            if next_col >= cols {
                next_col = 0;
                next_row += 1;
                if next_row >= rows {
                    scroll_window(
                        cpu,
                        p as u8,
                        true,
                        1,
                        0x07,
                        0,
                        0,
                        rows.saturating_sub(1) as u8,
                        cols.saturating_sub(1) as u8,
                    );
                    next_row = rows.saturating_sub(1);
                }
            }
            cpu.screen.cursors[p].col = next_col as u8;
            cpu.screen.cursors[p].row = next_row as u8;
            cpu.screen.text_version += 1;
        }
    }
    sync_bda_video(cpu);
}

fn write_dta_entry(cpu: &mut Cpu8086, search_key: u16, entry: &SearchEntry) {
    let seg = cpu.dta_segment;
    let off = cpu.dta_offset;
    for i in 0..43u16 {
        cpu.write_mem8(seg, off.wrapping_add(i), 0);
    }
    cpu.write_mem16(seg, off, search_key);
    cpu.write_mem8(seg, off.wrapping_add(21), entry.attrs);
    let (time, date) = pack_dos_time_date(entry.mtime);
    cpu.write_mem16(seg, off.wrapping_add(22), time);
    cpu.write_mem16(seg, off.wrapping_add(24), date);
    cpu.write_mem32(seg, off.wrapping_add(26), entry.size as u32);
    let name: String = entry.name.chars().take(12).collect();
    write_asciiz(cpu, seg, off.wrapping_add(30), &name);
}

pub fn dispatch_bios_dos_interrupt(cpu: &mut Cpu8086, int_num: u8) -> InterruptOutcome {
    let ah = ((cpu.regs.ax >> 8) & 0xFF) as u8;
    let al = (cpu.regs.ax & 0xFF) as u8;

    match int_num {
        0x00 => {
            cpu.error_message = Some(
                "divide error - overflow.\nto manually process this error,\nchange address of INT 0 in interrupt vector table."
                    .to_string(),
            );
            InterruptOutcome::Error
        }
        0x04 => InterruptOutcome::Continue,
        0x10 => handle_int10(cpu, ah, al),
        0x11 => {
            cpu.regs.ax = (cpu.ram[0x0410] as u16) | ((cpu.ram[0x0411] as u16) << 8);
            InterruptOutcome::Continue
        }
        0x12 => {
            cpu.regs.ax = (cpu.ram[0x0413] as u16) | ((cpu.ram[0x0414] as u16) << 8);
            InterruptOutcome::Continue
        }
        0x13 => handle_int13(cpu, ah, al),
        0x15 => {
            if ah == 0x86 {
                set_cf(cpu, false);
            }
            InterruptOutcome::Continue
        }
        0x16 => {
            if ah == 0x00 || ah == 0x10 {
                let Some(key) = cpu.pop_key() else {
                    return InterruptOutcome::WaitingKey;
                };
                cpu.regs.ax = ((key.scancode as u16) << 8) | (key.ascii as u16);
            } else if ah == 0x01 || ah == 0x11 {
                if let Some(key) = cpu.peek_key() {
                    set_zf(cpu, false);
                    cpu.regs.ax = ((key.scancode as u16) << 8) | (key.ascii as u16);
                } else {
                    set_zf(cpu, true);
                }
            }
            InterruptOutcome::Continue
        }
        0x17 => {
            if ah > 2 || cpu.regs.dx > 2 {
                cpu.regs.ax = (0x29u16 << 8) | (al as u16);
            } else {
                if ah == 0x00 {
                    cpu.write_port8(130, al);
                }
                cpu.regs.ax = (0x90u16 << 8) | (al as u16);
            }
            InterruptOutcome::Continue
        }
        0x19 => {
            cpu.screen
                .stdout_log
                .push_str("program requested reboot. the emulator halted.\n");
            InterruptOutcome::Halt
        }
        0x1A => {
            if ah == 0x00 {
                let dt = unix_ms_to_civil(now_millis());
                let ms_midnight = (((dt.hour as u64) * 3600
                    + (dt.minute as u64) * 60
                    + (dt.second as u64))
                    * 1000)
                    + (dt.millis as u64);
                let ticks = (((ms_midnight as f64) / 1000.0) * 18.20648) as u32;
                cpu.regs.cx = ((ticks >> 16) & 0xFFFF) as u16;
                cpu.regs.dx = (ticks & 0xFFFF) as u16;
                cpu.regs.ax &= 0xFF00; // AL = 0
            }
            InterruptOutcome::Continue
        }
        0x20 => InterruptOutcome::Halt,
        0x21 => handle_int21(cpu, ah, al),
        0x33 => handle_int33(cpu),
        _ => InterruptOutcome::Continue,
    }
}

fn handle_int10(cpu: &mut Cpu8086, ah: u8, al: u8) -> InterruptOutcome {
    match ah {
        0x00 => {
            let mode = match al {
                0x00 => 0x00,
                0x13 => 0x13,
                _ => 0x03,
            };
            cpu.screen.mode = mode;
            cpu.screen.cols = if mode == 0x03 { 80 } else { 40 };
            cpu.screen.rows = 25;
            cpu.screen.active_page = 0;
            cpu.screen.cursors = vec![CursorPos { row: 0, col: 0 }; 8];
            if mode == 0x13 {
                for i in 0xA0000..0xAFA00usize {
                    cpu.write_phys8(i, 0);
                }
                cpu.screen.vga_version += 1;
            } else {
                clear_all_text_vram(cpu, 0x07);
            }
            sync_bda_video(cpu);
        }
        0x01 => {
            let ch = ((cpu.regs.cx >> 8) & 0xFF) as u8;
            let cl = (cpu.regs.cx & 0xFF) as u8;
            cpu.screen.cursor_start = ch & 0x1F;
            cpu.screen.cursor_end = cl & 0x1F;
            cpu.screen.cursor_visible = (ch & 0x20) == 0;
        }
        0x02 => {
            let page = (((cpu.regs.bx >> 8) & 0xFF) as usize) & 7;
            let row = (((cpu.regs.dx >> 8) & 0xFF) as u16).min(cpu.screen.rows.saturating_sub(1)) as u8;
            let col = ((cpu.regs.dx & 0xFF) as u16).min(cpu.screen.cols.saturating_sub(1)) as u8;
            while cpu.screen.cursors.len() <= page {
                cpu.screen.cursors.push(CursorPos { row: 0, col: 0 });
            }
            cpu.screen.cursors[page] = CursorPos { row, col };
            sync_bda_video(cpu);
        }
        0x03 => {
            let page = (((cpu.regs.bx >> 8) & 0xFF) as usize) & 7;
            let cur = cpu
                .screen
                .cursors
                .get(page)
                .copied()
                .unwrap_or(CursorPos { row: 0, col: 0 });
            cpu.regs.dx = ((cur.row as u16) << 8) | (cur.col as u16);
            cpu.regs.cx = ((cpu.screen.cursor_start as u16) << 8) | (cpu.screen.cursor_end as u16);
        }
        0x05 => {
            cpu.screen.active_page = al & 7;
            sync_bda_video(cpu);
        }
        0x06 | 0x07 => {
            let bh = ((cpu.regs.bx >> 8) & 0xFF) as u8;
            let ch = ((cpu.regs.cx >> 8) & 0xFF) as u8;
            let cl = (cpu.regs.cx & 0xFF) as u8;
            let dh = ((cpu.regs.dx >> 8) & 0xFF) as u8;
            let dl = (cpu.regs.dx & 0xFF) as u8;
            let page = cpu.screen.active_page;
            scroll_window(cpu, page, ah == 0x06, al, bh, ch, cl, dh, dl);
        }
        0x08 => {
            let page = (((cpu.regs.bx >> 8) & 0xFF) as usize) & 7;
            let cur = cpu
                .screen
                .cursors
                .get(page)
                .copied()
                .unwrap_or(CursorPos { row: 0, col: 0 });
            let addr = 0xB8000
                + page * 0x1000
                + ((cur.row as usize) * (cpu.screen.cols as usize) + (cur.col as usize)) * 2;
            cpu.regs.ax = ((cpu.ram[addr + 1] as u16) << 8) | (cpu.ram[addr] as u16);
        }
        0x09 | 0x0A => {
            let page = (((cpu.regs.bx >> 8) & 0xFF) as usize) & 7;
            let attr = (cpu.regs.bx & 0xFF) as u8;
            let count = cpu.regs.cx as usize;
            let cur = cpu
                .screen
                .cursors
                .get(page)
                .copied()
                .unwrap_or(CursorPos { row: 0, col: 0 });
            let page_base = 0xB8000 + page * 0x1000;
            let cols = cpu.screen.cols as usize;
            let total_cells = cols * (cpu.screen.rows as usize);
            let mut cell = (cur.row as usize) * cols + (cur.col as usize);
            for _ in 0..count {
                if cell >= total_cells {
                    break;
                }
                let addr = page_base + cell * 2;
                cpu.write_phys8(addr, al);
                if ah == 0x09 {
                    cpu.write_phys8(addr + 1, attr);
                }
                cell += 1;
            }
            cpu.screen.text_version += 1;
        }
        0x0C => {
            if cpu.screen.mode == 0x13 {
                let x = cpu.regs.cx as usize;
                let y = cpu.regs.dx as usize;
                if x < 320 && y < 200 {
                    cpu.write_phys8(0xA0000 + y * 320 + x, al);
                    cpu.screen.vga_version += 1;
                }
            }
        }
        0x0D => {
            if cpu.screen.mode == 0x13 {
                let x = cpu.regs.cx as usize;
                let y = cpu.regs.dx as usize;
                let px = if x < 320 && y < 200 {
                    cpu.ram[0xA0000 + y * 320 + x]
                } else {
                    0
                };
                cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (px as u16);
            }
        }
        0x0E => {
            let page = cpu.screen.active_page;
            teletype_char(cpu, al, Some(page));
        }
        0x0F => {
            cpu.regs.ax = (((cpu.screen.cols & 0xFF) as u16) << 8) | (cpu.screen.mode as u16);
            cpu.regs.bx = (cpu.regs.bx & 0x00FF) | (((cpu.screen.active_page & 7) as u16) << 8);
        }
        0x10 => {
            if al == 0x03 {
                let bl = (cpu.regs.bx & 1) != 0;
                let cur = cpu.ram[0x0465];
                cpu.write_phys8(0x0465, if bl { cur | 0x20 } else { cur & !0x20 });
            }
        }
        0x13 => {
            let page = (((cpu.regs.bx >> 8) & 0xFF) as usize) & 7;
            let attr = (cpu.regs.bx & 0xFF) as u8;
            let count = cpu.regs.cx as usize;
            let start_row = (((cpu.regs.dx >> 8) & 0xFF) as u16).min(cpu.screen.rows.saturating_sub(1)) as u8;
            let start_col = ((cpu.regs.dx & 0xFF) as u16).min(cpu.screen.cols.saturating_sub(1)) as u8;
            while cpu.screen.cursors.len() <= page {
                cpu.screen.cursors.push(CursorPos { row: 0, col: 0 });
            }
            let saved = cpu.screen.cursors[page];
            cpu.screen.cursors[page] = CursorPos {
                row: start_row,
                col: start_col,
            };
            let bp = cpu.regs.bp;
            let es = cpu.regs.es;
            let stride: u16 = if al >= 2 { 2 } else { 1 };

            for i in 0..count {
                let off = bp.wrapping_add((i as u16).wrapping_mul(stride));
                let ch = cpu.read_mem8(es, off);
                let char_attr = if al >= 2 {
                    cpu.read_mem8(es, off.wrapping_add(1))
                } else {
                    attr
                };
                if matches!(ch, 0x07 | 0x08 | 0x0A | 0x0D) {
                    teletype_char(cpu, ch, Some(page as u8));
                } else {
                    let cur = cpu.screen.cursors[page];
                    let cols = cpu.screen.cols;
                    let rows = cpu.screen.rows;
                    let addr = 0xB8000
                        + page * 0x1000
                        + ((cur.row as usize) * (cols as usize) + (cur.col as usize)) * 2;
                    cpu.write_phys8(addr, ch);
                    cpu.write_phys8(addr + 1, char_attr);
                    let mut next_col = (cur.col as u16) + 1;
                    let mut next_row = cur.row as u16;
                    if next_col >= cols {
                        next_col = 0;
                        next_row += 1;
                        if next_row >= rows {
                            scroll_window(
                                cpu,
                                page as u8,
                                true,
                                1,
                                0x07,
                                0,
                                0,
                                rows.saturating_sub(1) as u8,
                                cols.saturating_sub(1) as u8,
                            );
                            next_row = rows.saturating_sub(1);
                        }
                    }
                    cpu.screen.cursors[page] = CursorPos {
                        row: next_row as u8,
                        col: next_col as u8,
                    };
                    cpu.screen.text_version += 1;
                }
            }
            if (al & 1) == 0 {
                cpu.screen.cursors[page] = saved;
            }
            sync_bda_video(cpu);
        }
        _ => {}
    }
    InterruptOutcome::Continue
}

fn handle_int13(cpu: &mut Cpu8086, ah: u8, al: u8) -> InterruptOutcome {
    let drive = (cpu.regs.dx & 0xFF) as u8;
    let head = ((cpu.regs.dx >> 8) & 0xFF) as usize;
    let ch = ((cpu.regs.cx >> 8) & 0xFF) as usize;
    let cl = (cpu.regs.cx & 0xFF) as usize;
    let cyl = ch | ((cl & 0xC0) << 2);
    let sector = cl & 0x3F;

    match ah {
        0x00 => {
            set_cf(cpu, false);
            cpu.regs.ax &= 0x00FF;
        }
        0x02 => {
            if drive != 0 {
                set_cf(cpu, true);
                cpu.regs.ax = 0x0100;
                return InterruptOutcome::Continue;
            }
            let Some(data) = cpu.floppy.read_sectors(cyl, head, sector, al as usize) else {
                set_cf(cpu, true);
                cpu.regs.ax = 0x0400;
                return InterruptOutcome::Continue;
            };
            let base_off = cpu.regs.bx;
            let es = cpu.regs.es;
            for (i, b) in data.into_iter().enumerate() {
                cpu.write_mem8(es, base_off.wrapping_add(i as u16), b);
            }
            set_cf(cpu, false);
            cpu.regs.ax = al as u16;
        }
        0x03 => {
            if drive != 0 {
                set_cf(cpu, true);
                cpu.regs.ax = 0x0100;
                return InterruptOutcome::Continue;
            }
            let len = (al as usize) * VirtualFloppy::SECTOR_SIZE;
            let mut buf = vec![0u8; len];
            let base_off = cpu.regs.bx;
            let es = cpu.regs.es;
            for (i, slot) in buf.iter_mut().enumerate() {
                *slot = cpu.read_mem8(es, base_off.wrapping_add(i as u16));
            }
            if !cpu.floppy.write_sectors(cyl, head, sector, al as usize, &buf) {
                set_cf(cpu, true);
                cpu.regs.ax = 0x0400;
                return InterruptOutcome::Continue;
            }
            set_cf(cpu, false);
            cpu.regs.ax = al as u16;
        }
        0x08 => {
            if drive != 0 {
                set_cf(cpu, true);
                cpu.regs.ax = (0x07u16 << 8) | (cpu.regs.ax & 0xFF);
                return InterruptOutcome::Continue;
            }
            set_cf(cpu, false);
            cpu.regs.ax &= 0x00FF;
            cpu.regs.bx = (cpu.regs.bx & 0xFF00) | 0x04;
            cpu.regs.cx = (79u16 << 8) | 18;
            cpu.regs.dx = (1u16 << 8) | 1;
            cpu.regs.es = 0xF400;
            cpu.regs.di = 0xAFC7;
        }
        _ => {
            set_cf(cpu, true);
            cpu.regs.ax = (0x01u16 << 8) | (al as u16);
        }
    }
    InterruptOutcome::Continue
}

fn handle_int21(cpu: &mut Cpu8086, ah: u8, al: u8) -> InterruptOutcome {
    match ah {
        0x01 => {
            let Some(key) = cpu.pop_key() else {
                return InterruptOutcome::WaitingKey;
            };
            if key.ascii != 0 {
                teletype_char(cpu, key.ascii, None);
            }
            cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (key.ascii as u16);
            InterruptOutcome::Continue
        }
        0x02 => {
            let dl = (cpu.regs.dx & 0xFF) as u8;
            teletype_char(cpu, dl, None);
            cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (dl as u16);
            InterruptOutcome::Continue
        }
        0x05 => {
            let dl = (cpu.regs.dx & 0xFF) as u8;
            cpu.write_port8(130, dl);
            InterruptOutcome::Continue
        }
        0x06 => {
            let dl = (cpu.regs.dx & 0xFF) as u8;
            if dl == 0xFF {
                if let Some(key) = cpu.pop_key() {
                    set_zf(cpu, false);
                    cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (key.ascii as u16);
                } else {
                    set_zf(cpu, true);
                    cpu.regs.ax &= 0xFF00;
                }
            } else {
                teletype_char(cpu, dl, None);
                cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (dl as u16);
            }
            InterruptOutcome::Continue
        }
        0x07 | 0x08 => {
            let Some(key) = cpu.pop_key() else {
                return InterruptOutcome::WaitingKey;
            };
            cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (key.ascii as u16);
            InterruptOutcome::Continue
        }
        0x09 => {
            let ds = cpu.regs.ds;
            let dx = cpu.regs.dx;
            const MAX_SCAN: u32 = 2000;
            let mut found = false;
            let mut bytes = Vec::new();
            for i in 0..MAX_SCAN {
                let b = cpu.read_mem8(ds, dx.wrapping_add(i as u16));
                if b == 0x24 {
                    found = true;
                    break;
                }
                bytes.push(b);
            }
            if !found {
                let phys = (((ds as u32) << 4) + (dx as u32)) & 0xFFFFF;
                cpu.error_message = Some(format!(
                    "INT 21h, AH=09h -\naddress: {:05X}\nbyte 24h not found after 2000 bytes.\n; correct example of INT 21h/9h:\nmov dx, offset msg\nmov ah, 9\nint 21h\nret\nmsg db \"hello world$\"",
                    phys
                ));
                return InterruptOutcome::Error;
            }
            for b in bytes {
                teletype_char(cpu, b, None);
            }
            cpu.regs.ax = (cpu.regs.ax & 0xFF00) | 0x24;
            InterruptOutcome::Continue
        }
        0x0A => {
            let ds = cpu.regs.ds;
            let dx = cpu.regs.dx;
            let max_len = cpu.read_mem8(ds, dx) as usize;
            if max_len == 0 {
                return InterruptOutcome::Continue;
            }
            loop {
                let Some(key) = cpu.pop_key() else {
                    return InterruptOutcome::WaitingKey;
                };
                let ch = key.ascii;
                if ch == 0 {
                    continue;
                }
                if ch == 0x0D {
                    teletype_char(cpu, 0x0D, None);
                    let buf = std::mem::take(&mut cpu.dos_line_buffer);
                    let count = buf.len();
                    cpu.write_mem8(ds, dx.wrapping_add(1), count as u8);
                    for (i, b) in buf.into_iter().enumerate() {
                        cpu.write_mem8(ds, dx.wrapping_add(2 + i as u16), b);
                    }
                    cpu.write_mem8(ds, dx.wrapping_add(2 + count as u16), 0x0D);
                    return InterruptOutcome::Continue;
                } else if ch == 0x08 {
                    if !cpu.dos_line_buffer.is_empty() {
                        cpu.dos_line_buffer.pop();
                        teletype_char(cpu, 0x08, None);
                        teletype_char(cpu, 0x20, None);
                        teletype_char(cpu, 0x08, None);
                    }
                } else if cpu.dos_line_buffer.len() < max_len.saturating_sub(1) {
                    cpu.dos_line_buffer.push(ch);
                    teletype_char(cpu, ch, None);
                } else {
                    cpu.trigger_beep();
                }
            }
        }
        0x0B => {
            let has = cpu.peek_key().is_some();
            cpu.regs.ax = (cpu.regs.ax & 0xFF00) | if has { 0xFF } else { 0x00 };
            InterruptOutcome::Continue
        }
        0x0C => {
            if !cpu.int21_0c_flushed {
                cpu.clear_keys();
                cpu.int21_0c_flushed = true;
            }
            if matches!(al, 0x01 | 0x06 | 0x07 | 0x08 | 0x0A) {
                let outcome = handle_int21(cpu, al, 0);
                if outcome != InterruptOutcome::WaitingKey {
                    cpu.int21_0c_flushed = false;
                }
                return outcome;
            }
            cpu.int21_0c_flushed = false;
            cpu.error_message = Some(format!("wrong AL value for INT 21h/AH=0Ch: {:02X}h", al));
            InterruptOutcome::Error
        }
        0x0E => {
            let drives = cpu.vdrive.select_drive((cpu.regs.dx & 0xFF) as u8);
            cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (drives as u16);
            InterruptOutcome::Continue
        }
        0x19 => {
            let cur = cpu.vdrive.get_current_drive();
            cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (cur as u16);
            InterruptOutcome::Continue
        }
        0x1A => {
            cpu.dta_segment = cpu.regs.ds;
            cpu.dta_offset = cpu.regs.dx;
            InterruptOutcome::Continue
        }
        0x25 => {
            let base = (al as usize) * 4;
            let dx = cpu.regs.dx;
            let ds = cpu.regs.ds;
            cpu.write_phys16(base, dx);
            cpu.write_phys16(base + 2, ds);
            InterruptOutcome::Continue
        }
        0x2A => {
            let dt = unix_ms_to_civil(now_millis());
            cpu.regs.cx = dt.year as u16;
            cpu.regs.dx = ((dt.month as u16) << 8) | (dt.day as u16);
            cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (dt.dow as u16);
            InterruptOutcome::Continue
        }
        0x2C => {
            let dt = unix_ms_to_civil(now_millis());
            cpu.regs.cx = ((dt.hour as u16) << 8) | (dt.minute as u16);
            let hundredths = (dt.millis / 10) as u8;
            cpu.regs.dx = ((dt.second as u16) << 8) | (hundredths as u16);
            InterruptOutcome::Continue
        }
        0x2F => {
            cpu.regs.es = cpu.dta_segment;
            cpu.regs.bx = cpu.dta_offset;
            InterruptOutcome::Continue
        }
        0x33 => {
            match al {
                0x00 => {
                    cpu.regs.dx &= 0xFF00; // DL = 0 (Ctrl-Break check off)
                    set_cf(cpu, false);
                }
                0x01 => {
                    set_cf(cpu, false);
                }
                _ => {
                    set_cf(cpu, false);
                }
            }
            InterruptOutcome::Continue
        }
        0x35 => {
            let base = (al as usize) * 4;
            cpu.regs.bx = (cpu.ram[base] as u16) | ((cpu.ram[base + 1] as u16) << 8);
            cpu.regs.es = (cpu.ram[base + 2] as u16) | ((cpu.ram[base + 3] as u16) << 8);
            InterruptOutcome::Continue
        }
        0x39 => {
            let path = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            match cpu.vdrive.mkdir(&path) {
                Ok(()) => set_cf(cpu, false),
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x3A => {
            let path = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            match cpu.vdrive.rmdir(&path) {
                Ok(()) => set_cf(cpu, false),
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x3B => {
            let path = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            match cpu.vdrive.chdir(&path) {
                Ok(()) => set_cf(cpu, false),
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x3C => {
            let path = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            match cpu.vdrive.create_file(&path, cpu.regs.cx) {
                Ok(fd) => {
                    set_cf(cpu, false);
                    cpu.regs.ax = fd;
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x3D => {
            let path = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            if path.trim().is_empty() {
                set_cf(cpu, true);
                cpu.regs.ax = dos_err::FILE_NOT_FOUND;
                return InterruptOutcome::Continue;
            }
            if (al & 0x07) > 2 {
                set_cf(cpu, true);
                cpu.regs.ax = 12; // Invalid access code
                return InterruptOutcome::Continue;
            }
            match cpu.vdrive.open_file(&path, al) {
                Ok(fd) => {
                    set_cf(cpu, false);
                    cpu.regs.ax = fd;
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x3E => {
            match cpu.vdrive.close_file(cpu.regs.bx) {
                Ok(()) => set_cf(cpu, false),
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x3F => {
            let fd = cpu.regs.bx;
            let count = cpu.regs.cx as usize;
            if fd == 0 {
                let mut out = Vec::new();
                while out.len() < count {
                    let Some(k) = cpu.pop_key() else {
                        if out.is_empty() {
                            return InterruptOutcome::WaitingKey;
                        }
                        break;
                    };
                    out.push(k.ascii);
                    if k.ascii == 0x0D {
                        break;
                    }
                }
                let ds = cpu.regs.ds;
                let dx = cpu.regs.dx;
                let len = out.len();
                for (i, b) in out.into_iter().enumerate() {
                    cpu.write_mem8(ds, dx.wrapping_add(i as u16), b);
                }
                set_cf(cpu, false);
                cpu.regs.ax = len as u16;
                return InterruptOutcome::Continue;
            }
            match cpu.vdrive.read_file(fd, count) {
                Ok(bytes) => {
                    let ds = cpu.regs.ds;
                    let dx = cpu.regs.dx;
                    let len = bytes.len();
                    for (i, b) in bytes.into_iter().enumerate() {
                        cpu.write_mem8(ds, dx.wrapping_add(i as u16), b);
                    }
                    set_cf(cpu, false);
                    cpu.regs.ax = len as u16;
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x40 => {
            let fd = cpu.regs.bx;
            let count = cpu.regs.cx as usize;
            let ds = cpu.regs.ds;
            let dx = cpu.regs.dx;
            if fd == 1 || fd == 2 {
                for i in 0..count {
                    let b = cpu.read_mem8(ds, dx.wrapping_add(i as u16));
                    teletype_char(cpu, b, None);
                }
                set_cf(cpu, false);
                cpu.regs.ax = count as u16;
                return InterruptOutcome::Continue;
            }
            let mut buf = vec![0u8; count];
            for (i, slot) in buf.iter_mut().enumerate() {
                *slot = cpu.read_mem8(ds, dx.wrapping_add(i as u16));
            }
            match cpu.vdrive.write_file(fd, &buf) {
                Ok(written) => {
                    set_cf(cpu, false);
                    cpu.regs.ax = written as u16;
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x41 => {
            let path = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            match cpu.vdrive.unlink(&path) {
                Ok(()) => set_cf(cpu, false),
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x42 => {
            let combined = (((cpu.regs.cx as u32) << 16) | (cpu.regs.dx as u32)) as i32;
            match cpu.vdrive.seek(cpu.regs.bx, al, combined) {
                Ok(pos) => {
                    set_cf(cpu, false);
                    cpu.regs.dx = ((pos >> 16) & 0xFFFF) as u16;
                    cpu.regs.ax = (pos & 0xFFFF) as u16;
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x43 => {
            let path = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            match cpu.vdrive.chmod(&path, al == 1, cpu.regs.cx) {
                Ok(attrs) => {
                    set_cf(cpu, false);
                    if al == 0 {
                        cpu.regs.cx = attrs as u16;
                    }
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x47 => {
            match cpu.vdrive.get_cwd((cpu.regs.dx & 0xFF) as u8) {
                Ok(path) => {
                    write_asciiz(cpu, cpu.regs.ds, cpu.regs.si, &path);
                    set_cf(cpu, false);
                    cpu.regs.ax = 0x0100;
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x48 => {
            const MEM_START: u32 = 0x2000;
            const MEM_END: u32 = 0xA000;
            let req = cpu.regs.bx as u32;
            let mut cursor = MEM_START;
            let mut max_avail: u32 = 0;
            let mut alloc_seg: Option<u16> = None;

            for &(seg, size) in &cpu.dos_mem_blocks {
                let s = seg as u32;
                if s > cursor {
                    let gap = s - cursor;
                    if gap > max_avail {
                        max_avail = gap;
                    }
                    if alloc_seg.is_none() && gap >= req {
                        alloc_seg = Some(cursor as u16);
                    }
                }
                cursor = cursor.max(s.saturating_add(size as u32));
            }
            if MEM_END > cursor {
                let gap = MEM_END - cursor;
                if gap > max_avail {
                    max_avail = gap;
                }
                if alloc_seg.is_none() && gap >= req {
                    alloc_seg = Some(cursor as u16);
                }
            }

            if let Some(seg) = alloc_seg {
                cpu.dos_mem_blocks.push((seg, cpu.regs.bx));
                cpu.dos_mem_blocks.sort_by_key(|&(s, _)| s);
                set_cf(cpu, false);
                cpu.regs.ax = seg;
            } else {
                set_cf(cpu, true);
                cpu.regs.ax = 8; // Insufficient memory
                cpu.regs.bx = max_avail.min(0xFFFF) as u16;
            }
            InterruptOutcome::Continue
        }
        0x49 => {
            let seg = cpu.regs.es;
            if let Some(pos) = cpu.dos_mem_blocks.iter().position(|&(s, _)| s == seg) {
                cpu.dos_mem_blocks.remove(pos);
                set_cf(cpu, false);
            } else {
                set_cf(cpu, true);
                cpu.regs.ax = 9; // Invalid memory block address
            }
            InterruptOutcome::Continue
        }
        0x4A => {
            const MEM_END: u32 = 0xA000;
            let seg = cpu.regs.es;
            let req = cpu.regs.bx as u32;
            if let Some(idx) = cpu.dos_mem_blocks.iter().position(|&(s, _)| s == seg) {
                let next_start = if idx + 1 < cpu.dos_mem_blocks.len() {
                    cpu.dos_mem_blocks[idx + 1].0 as u32
                } else {
                    MEM_END
                };
                let max_avail = next_start.saturating_sub(seg as u32);
                if req <= max_avail {
                    cpu.dos_mem_blocks[idx].1 = cpu.regs.bx;
                    set_cf(cpu, false);
                } else {
                    set_cf(cpu, true);
                    cpu.regs.ax = 8; // Insufficient memory
                    cpu.regs.bx = max_avail.min(0xFFFF) as u16;
                }
            } else {
                set_cf(cpu, true);
                cpu.regs.ax = 9; // Invalid memory block address
            }
            InterruptOutcome::Continue
        }
        0x4C => {
            cpu.exit_code = al;
            InterruptOutcome::Halt
        }
        0x4E => {
            let pattern = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            match cpu.vdrive.find_first(&pattern, cpu.regs.cx) {
                Ok((search_key, entry)) => {
                    write_dta_entry(cpu, search_key, &entry);
                    set_cf(cpu, false);
                    cpu.regs.ax = 0;
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x4F => {
            let search_key = cpu.read_mem16(cpu.dta_segment, cpu.dta_offset);
            match cpu.vdrive.find_next(search_key) {
                Ok(entry) => {
                    write_dta_entry(cpu, search_key, &entry);
                    set_cf(cpu, false);
                    cpu.regs.ax = 0;
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x56 => {
            let old_path = read_asciiz(cpu, cpu.regs.ds, cpu.regs.dx, 260);
            let new_path = read_asciiz(cpu, cpu.regs.es, cpu.regs.di, 260);
            match cpu.vdrive.rename(&old_path, &new_path) {
                Ok(()) => set_cf(cpu, false),
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        0x57 => {
            match cpu
                .vdrive
                .get_set_file_time(cpu.regs.bx, al == 1, cpu.regs.cx, cpu.regs.dx)
            {
                Ok((time, date)) => {
                    set_cf(cpu, false);
                    if al == 0 {
                        cpu.regs.cx = time;
                        cpu.regs.dx = date;
                    }
                }
                Err(e) => {
                    set_cf(cpu, true);
                    cpu.regs.ax = e;
                }
            }
            InterruptOutcome::Continue
        }
        _ => {
            set_cf(cpu, true);
            cpu.regs.ax = dos_err::INVALID_FUNCTION;
            InterruptOutcome::Continue
        }
    }
}

fn handle_int33(cpu: &mut Cpu8086) -> InterruptOutcome {
    match cpu.regs.ax {
        0x0000 => {
            cpu.mouse.installed = true;
            cpu.mouse.visible = false;
            cpu.regs.ax = 0xFFFF;
            cpu.regs.bx = 2;
        }
        0x0001 => {
            cpu.mouse.visible = true;
        }
        0x0002 => {
            cpu.mouse.visible = false;
        }
        0x0003 => {
            cpu.regs.bx = (cpu.mouse.buttons & 0x07) as u16;
            let scale = if cpu.screen.mode == 0x13 { 2 } else { 1 };
            cpu.regs.cx = cpu.mouse.x.wrapping_mul(scale);
            cpu.regs.dx = cpu.mouse.y;
        }
        0x0004 => {
            let scale = if cpu.screen.mode == 0x13 { 2 } else { 1 };
            cpu.mouse.x = cpu.regs.cx / scale;
            cpu.mouse.y = cpu.regs.dx;
        }
        _ => {}
    }
    InterruptOutcome::Continue
}
