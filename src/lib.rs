#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-boot-entry: boot-loader entry management.
//!
//! Reads and writes systemd-boot style `.conf` entries (the format
//! also understood by rEFInd and sd-boot tooling): `title`, `linux`,
//! `initrd`, `options`, `version` keys, `#` comments, `+`-prefixed
//! "new entry" markers. Entries live in a directory (default
//! `/boot/loader/entries`, overridable via `SIGMAOS_BOOT_ENTRIES_DIR`
//! or `BootEntryStore::with_dir`). Listing, parsing, creation and
//! removal operate on real files; malformed entries fail fast.

use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum BootEntryError {
    Io(std::io::Error),
    Parse {
        file: PathBuf,
        line: usize,
        reason: String,
    },
    MissingTitle,
    MissingLinux,
    InvalidName(String),
}

impl fmt::Display for BootEntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::Parse { file, line, reason } => {
                write!(f, "{}:{}: {reason}", file.display(), line)
            }
            Self::MissingTitle => write!(f, "entry has no title"),
            Self::MissingLinux => write!(f, "entry has no linux kernel path"),
            Self::InvalidName(n) => write!(f, "invalid entry name {n:?}"),
        }
    }
}

impl std::error::Error for BootEntryError {}

impl From<std::io::Error> for BootEntryError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// One parsed boot entry (`.conf` file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Entry title shown in the boot menu.
    pub title: String,
    /// Kernel image path (relative to the ESP or absolute).
    pub linux: String,
    /// Initrd image paths.
    pub initrds: Vec<String>,
    /// Kernel command line.
    pub options: String,
    /// Optional version field (sd-boot `version` token).
    pub version: Option<String>,
}

/// Parse one `.conf` entry. `#` starts a comment; `+` at line start is
/// the sd-boot "try/boot counting" marker and is stripped.
pub fn parse_entry(text: &str) -> Result<Entry, BootEntryError> {
    let mut title = None;
    let mut linux = None;
    let mut initrds = Vec::new();
    let mut options = String::new();
    let mut version = None;

    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix('+').unwrap_or(line).trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) =
            line.split_once(char::is_whitespace)
                .ok_or_else(|| BootEntryError::Parse {
                    file: PathBuf::new(),
                    line: line_no,
                    reason: format!("expected 'key value', got {line:?}"),
                })?;
        let value = value.trim();
        match key {
            "title" => title = Some(value.to_string()),
            "linux" => linux = Some(value.to_string()),
            "initrd" => initrds.push(value.to_string()),
            "options" => options = value.to_string(),
            "version" => version = Some(value.to_string()),
            other => {
                return Err(BootEntryError::Parse {
                    file: PathBuf::new(),
                    line: line_no,
                    reason: format!("unknown key {other:?}"),
                })
            }
        }
    }

    let title = title.ok_or(BootEntryError::MissingTitle)?;
    let linux = linux.ok_or(BootEntryError::MissingLinux)?;
    Ok(Entry {
        title,
        linux,
        initrds,
        options,
        version,
    })
}

/// Serialize an entry back to `.conf` text.
pub fn render_entry(e: &Entry) -> String {
    let mut out = format!("title {}\nlinux {}\n", e.title, e.linux);
    for i in &e.initrds {
        out.push_str(&format!("initrd {i}\n"));
    }
    if !e.options.is_empty() {
        out.push_str(&format!("options {}\n", e.options));
    }
    if let Some(v) = &e.version {
        out.push_str(&format!("version {v}\n"));
    }
    out
}

/// Directory-backed entry store.
pub struct BootEntry {
    dir: PathBuf,
}

impl BootEntry {
    /// Default entries dir: `$SIGMAOS_BOOT_ENTRIES_DIR`, else
    /// `/boot/loader/entries`.
    pub fn new() -> Self {
        let dir = std::env::var_os("SIGMAOS_BOOT_ENTRIES_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/boot/loader/entries"));
        Self { dir }
    }

    pub fn with_dir(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// List all `.conf` files, sorted by name.
    pub fn files(&self) -> Result<Vec<PathBuf>, BootEntryError> {
        let mut files: Vec<PathBuf> = Vec::new();
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                for ent in rd {
                    let ent = ent?;
                    let p = ent.path();
                    if p.extension().and_then(|e| e.to_str()) == Some("conf") {
                        files.push(p);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(files),
            Err(e) => return Err(e.into()),
        }
        files.sort();
        Ok(files)
    }

    /// Parse every entry file. A single malformed file fails the whole
    /// listing (fail-fast, no silent skips).
    pub fn list(&self) -> Result<Vec<(PathBuf, Entry)>, BootEntryError> {
        let mut out = Vec::new();
        for f in self.files()? {
            let text = std::fs::read_to_string(&f)?;
            let entry = parse_entry(&text).map_err(|e| match e {
                BootEntryError::Parse { line, reason, .. } => BootEntryError::Parse {
                    file: f.clone(),
                    line,
                    reason,
                },
                other => BootEntryError::Parse {
                    file: f.clone(),
                    line: 0,
                    reason: other.to_string(),
                },
            })?;
            out.push((f, entry));
        }
        Ok(out)
    }

    /// Load one entry by file name (must end in `.conf`; path
    /// traversal rejected).
    pub fn load(&self, name: &str) -> Result<Entry, BootEntryError> {
        validate_name(name)?;
        let path = self.dir.join(name);
        let text = std::fs::read_to_string(&path)?;
        parse_entry(&text).map_err(|e| match e {
            BootEntryError::Parse { line, reason, .. } => BootEntryError::Parse {
                file: path.clone(),
                line,
                reason,
            },
            other => BootEntryError::Parse {
                file: path,
                line: 0,
                reason: other.to_string(),
            },
        })
    }

    /// Write a new entry file. `name` must be a plain `.conf` file
    /// name inside the store dir.
    pub fn create(&self, name: &str, entry: &Entry) -> Result<PathBuf, BootEntryError> {
        validate_name(name)?;
        if entry.title.trim().is_empty() {
            return Err(BootEntryError::MissingTitle);
        }
        if entry.linux.trim().is_empty() {
            return Err(BootEntryError::MissingLinux);
        }
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(name);
        std::fs::write(&path, render_entry(entry))?;
        Ok(path)
    }

    /// Remove an entry file. Missing files are an error.
    pub fn remove(&self, name: &str) -> Result<(), BootEntryError> {
        validate_name(name)?;
        std::fs::remove_file(self.dir.join(name))?;
        Ok(())
    }
}

impl Default for BootEntry {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_name(name: &str) -> Result<(), BootEntryError> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name == "."
        || name == ".."
        || !name.ends_with(".conf")
    {
        return Err(BootEntryError::InvalidName(name.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# SigmaOS
+title SigmaOS (LTS)
+linux /vmlinuz-linux
+initrd /initramfs-linux.img
+options root=UUID=abcd rw quiet
+version 6.1.0
";

    #[test]
    fn test_parse_full_entry() {
        let e = parse_entry(SAMPLE).unwrap();
        assert_eq!(e.title, "SigmaOS (LTS)");
        assert_eq!(e.linux, "/vmlinuz-linux");
        assert_eq!(e.initrds, ["/initramfs-linux.img"]);
        assert_eq!(e.options, "root=UUID=abcd rw quiet");
        assert_eq!(e.version.as_deref(), Some("6.1.0"));
    }

    #[test]
    fn test_parse_minimal() {
        let e = parse_entry("title T\nlinux /vmlinuz\n").unwrap();
        assert_eq!(e.title, "T");
        assert!(e.initrds.is_empty());
        assert!(e.options.is_empty());
    }

    #[test]
    fn test_parse_missing_title() {
        assert!(matches!(
            parse_entry("linux /vmlinuz\n"),
            Err(BootEntryError::MissingTitle)
        ));
    }

    #[test]
    fn test_parse_missing_linux() {
        assert!(matches!(
            parse_entry("title T\n"),
            Err(BootEntryError::MissingLinux)
        ));
    }

    #[test]
    fn test_parse_unknown_key() {
        let text = "title T\nlinux /v\nbogus x\n".to_string();
        assert!(matches!(
            parse_entry(&text),
            Err(BootEntryError::Parse { .. })
        ));
    }

    #[test]
    fn test_render_roundtrip() {
        let e = parse_entry(SAMPLE).unwrap();
        let text = render_entry(&e);
        let e2 = parse_entry(&text).unwrap();
        assert_eq!(e, e2);
    }

    #[test]
    fn test_store_create_list_remove() {
        let dir = std::env::temp_dir().join(format!("sigmaos-be-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = BootEntry::with_dir(&dir);
        let e = parse_entry(SAMPLE).unwrap();
        store.create("sigmaos.conf", &e).unwrap();
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].1.title, "SigmaOS (LTS)");
        assert_eq!(store.load("sigmaos.conf").unwrap().linux, "/vmlinuz-linux");
        store.remove("sigmaos.conf").unwrap();
        assert!(store.list().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_traversal_rejected() {
        let store = BootEntry::with_dir("/tmp");
        assert!(store.load("../etc/passwd").is_err());
        assert!(store.load("x.conf/../../etc/passwd").is_err());
        assert!(store
            .create("noext", &parse_entry(SAMPLE).unwrap())
            .is_err());
    }
}
