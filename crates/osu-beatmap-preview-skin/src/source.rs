//! 皮肤素材源抽象与实现，支持目录，文件或内存中的 ZIP（.osk/.osz）和内存文件集合。

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Seek};
use std::path::{Path, PathBuf};

use zip::ZipArchive;

const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 8192;

pub trait SkinSource {
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>>;
}

pub(crate) fn normalize_path(path: &str) -> Option<String> {
    if path.is_empty()
        || path.contains('\0')
        || path.starts_with('/')
        || path.starts_with('\\')
        || has_drive_prefix(path)
    {
        return None;
    }

    let mut segments = Vec::new();
    for segment in path.split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return None;
        }
        // 防止 `./c:/a` 折叠后首段变成盘符，确保重复调用幂等。
        if segments.is_empty() && has_drive_prefix(segment) {
            return None;
        }
        segments.push(segment.to_lowercase());
    }

    (!segments.is_empty()).then(|| segments.join("/"))
}

fn has_drive_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

pub(crate) fn read_limited<R: Read>(reader: R, total_read_bytes: &mut u64) -> io::Result<Vec<u8>> {
    let remaining = MAX_TOTAL_BYTES.saturating_sub(*total_read_bytes);
    if remaining == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "skin source exceeds total read limit",
        ));
    }

    let limit = MAX_FILE_BYTES.min(remaining);
    let mut buf = Vec::new();
    // 多读 1 字节检测超限，即使超限或 CRC 失败也计入累计预算。
    let res = reader.take(limit.saturating_add(1)).read_to_end(&mut buf);
    *total_read_bytes = total_read_bytes.saturating_add(buf.len() as u64);
    res?;

    if buf.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "skin asset exceeds read size limit",
        ));
    }
    Ok(buf)
}

#[derive(Debug)]
pub struct DirSkinSource {
    index: HashMap<String, PathBuf>,
    total_read_bytes: u64,
}

impl DirSkinSource {
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        let root = root.as_ref();
        if !root.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "skin directory does not exist",
            ));
        }

        let mut index = HashMap::new();
        let mut stack = vec![(root.to_path_buf(), String::new())];
        let mut scanned = 0usize;

        while let Some((dir, rel_prefix)) = stack.pop() {
            for entry in fs::read_dir(&dir)? {
                scanned += 1;
                if scanned > MAX_ENTRIES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "skin directory exceeds max entry limit",
                    ));
                }

                let entry = entry?;
                // 不跟随符号链接，避免越出根目录。
                let file_type = entry.file_type()?;
                let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let rel_path = if rel_prefix.is_empty() {
                    name
                } else {
                    format!("{rel_prefix}/{name}")
                };

                if file_type.is_dir() {
                    stack.push((entry.path(), rel_path));
                } else if file_type.is_file() {
                    if let Some(key) = normalize_path(&rel_path) {
                        index.entry(key).or_insert_with(|| entry.path());
                    }
                }
            }
        }

        Ok(Self {
            index,
            total_read_bytes: 0,
        })
    }
}

impl SkinSource for DirSkinSource {
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>> {
        let Some(key) = normalize_path(path) else {
            return Ok(None);
        };
        let Some(file_path) = self.index.get(&key) else {
            return Ok(None);
        };
        let file = File::open(file_path)?;
        read_limited(file, &mut self.total_read_bytes).map(Some)
    }
}

/// 会话持有压缩数据，第一次需要皮肤时才解析中央目录。Bytes 与游标共享底层分配。
pub struct SkinArchive {
    bytes: bytes::Bytes,
    source: Option<ZipSkinSource<Cursor<bytes::Bytes>>>,
}

impl SkinArchive {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes: bytes.into(),
            source: None,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn begin_load(&mut self) -> io::Result<&mut dyn SkinSource> {
        if self.source.is_none() {
            self.source = Some(ZipSkinSource::from_bytes(self.bytes.clone())?);
        }
        let source = self.source.as_mut().expect("压缩包已建立索引");
        // 读取限额针对一次映射，切换模式或重新启用覆盖不沿用上次的消耗。
        source.total_read_bytes = 0;
        Ok(source)
    }
}

pub struct ZipSkinSource<R = Cursor<Vec<u8>>> {
    archive: ZipArchive<R>,
    index: HashMap<String, usize>,
    total_read_bytes: u64,
}

impl<R: AsRef<[u8]>> ZipSkinSource<Cursor<R>> {
    pub fn from_bytes(bytes: R) -> io::Result<Self> {
        Self::from_reader(Cursor::new(bytes))
    }
}

impl<R: Read + Seek> ZipSkinSource<R> {
    pub fn from_reader(reader: R) -> io::Result<Self> {
        let archive = ZipArchive::new(reader)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        Self::from_archive(archive)
    }

    pub fn from_archive(archive: ZipArchive<R>) -> io::Result<Self> {
        if archive.len() > MAX_ENTRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "skin archive exceeds max entry limit",
            ));
        }

        let mut index = HashMap::new();
        // 中央目录已在内存中，建立索引时无需逐个读取本地文件头。
        for (idx, name) in archive.file_names().enumerate() {
            if name.ends_with(['/', '\\']) {
                continue;
            }
            if let Some(key) = normalize_path(name) {
                index.entry(key).or_insert(idx);
            }
        }

        Ok(Self {
            archive,
            index,
            total_read_bytes: 0,
        })
    }
}

impl<R: Read + Seek> SkinSource for ZipSkinSource<R> {
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>> {
        let Some(key) = normalize_path(path) else {
            return Ok(None);
        };
        let Some(&idx) = self.index.get(&key) else {
            return Ok(None);
        };
        let entry = self
            .archive
            .by_index(idx)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        read_limited(entry, &mut self.total_read_bytes).map(Some)
    }
}

#[derive(Debug, Default)]
pub struct MemorySkinSource {
    files: HashMap<String, Vec<u8>>,
    total_read_bytes: u64,
}

impl MemorySkinSource {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_entries(entries: impl IntoIterator<Item = (String, Vec<u8>)>) -> io::Result<Self> {
        let mut source = Self::new();
        for (path, data) in entries {
            source.insert(&path, data)?;
        }
        Ok(source)
    }

    pub fn insert(&mut self, path: &str, data: Vec<u8>) -> io::Result<bool> {
        let Some(key) = normalize_path(path) else {
            return Ok(false);
        };
        if data.len() as u64 > MAX_FILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "skin asset exceeds read size limit",
            ));
        }
        if !self.files.contains_key(&key) && self.files.len() >= MAX_ENTRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "memory skin source exceeds max entry limit",
            ));
        }
        self.files.insert(key, data);
        Ok(true)
    }
}

impl SkinSource for MemorySkinSource {
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>> {
        let Some(key) = normalize_path(path) else {
            return Ok(None);
        };
        let Some(data) = self.files.get(&key) else {
            return Ok(None);
        };
        let remaining = MAX_TOTAL_BYTES.saturating_sub(self.total_read_bytes);
        if remaining == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "skin source exceeds total read limit",
            ));
        }
        let len = data.len() as u64;
        if len > MAX_FILE_BYTES || len > remaining {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "skin asset exceeds read size limit",
            ));
        }
        self.total_read_bytes = self.total_read_bytes.saturating_add(len);
        Ok(Some(data.clone()))
    }
}
