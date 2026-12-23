//! 只读解析 .NET 程序集的嵌入资源，不加载或执行 DLL 中的代码。

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use object::pe::{ImageCor20Header, IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR};
use object::read::pe::{ImageNtHeaders, PeFile, PeFile32, PeFile64};
use object::read::{ReadCache, ReadRef};

use crate::source::{normalize_path, read_limited, SkinSource};

const PREFIX: &str = "osu.Game.Resources.Skins.Legacy.";

pub struct ClassicSource {
    file: File,
    index: HashMap<String, u32>,
    start: u64,
    size: u32,
    total_read_bytes: u64,
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

impl ClassicSource {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let cache = ReadCache::new(&mut file);
        let (index, start, size) = if let Ok(pe) = PeFile32::parse(&cache) {
            Self::from_pe(pe)
        } else {
            Self::from_pe(PeFile64::parse(&cache).map_err(invalid)?)
        }?;
        Ok(Self {
            file,
            index,
            start: start.into(),
            size,
            total_read_bytes: 0,
        })
    }

    fn from_pe<'a, Pe: ImageNtHeaders>(
        pe: PeFile<'a, Pe, impl ReadRef<'a>>,
    ) -> io::Result<(HashMap<String, u32>, u32, u32)> {
        let sections = pe.section_table();
        let (offset, size) = pe
            .data_directory(IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR)
            .ok_or_else(|| invalid("缺少 .NET 目录"))?
            .file_range(&sections)
            .map_err(invalid)?;
        if (size as usize) < size_of::<ImageCor20Header>() {
            return Err(invalid(".NET 头部不完整"));
        }
        let data = pe.data();
        let header: &ImageCor20Header = data
            .read_at(offset.into())
            .map_err(|_| invalid("无法读取 .NET 头部"))?;
        let (start, size) = header.resources.file_range(&sections).map_err(invalid)?;
        let (offset, len) = header.meta_data.file_range(&sections).map_err(invalid)?;
        if len > 16 * 1024 * 1024 {
            return Err(invalid(".NET 元数据超过 16 MiB"));
        }
        let bytes = data
            .read_bytes_at(offset.into(), len.into())
            .map_err(|_| invalid("元数据不完整"))?;
        let metadata = clrmeta::Metadata::parse(bytes).map_err(invalid)?;
        let mut index = HashMap::new();
        for row in metadata.manifest_resources {
            if !row.implementation.is_null() {
                continue;
            }
            let name = metadata.strings.get(row.name).map_err(invalid)?;
            if let Some(path) = name.strip_prefix(PREFIX).and_then(normalize_path) {
                index.insert(path, row.offset);
            }
        }
        if index.is_empty() {
            return Err(invalid("未找到 Skins/Legacy 资源"));
        }
        Ok((index, start, size))
    }
}

impl SkinSource for ClassicSource {
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>> {
        let Some(&offset) = self.index.get(path) else {
            return Ok(None);
        };
        // ManifestResource 偏移相对于托管资源区，每项以小端 u32 长度开头。
        let available = self
            .size
            .checked_sub(offset)
            .and_then(|n| n.checked_sub(4))
            .ok_or_else(|| invalid("资源偏移越界"))?;
        self.file
            .seek(SeekFrom::Start(self.start + u64::from(offset)))?;
        let mut len = [0; 4];
        self.file.read_exact(&mut len)?;
        let len = u32::from_le_bytes(len);
        if len > available {
            return Err(invalid("资源长度越界"));
        }
        let bytes = read_limited(
            (&mut self.file).take(len.into()),
            &mut self.total_read_bytes,
        )?;
        if bytes.len() != len as usize {
            return Err(invalid("资源不完整"));
        }
        Ok(Some(bytes))
    }
}

// 未触发 Classic 时不打开 DLL，打开失败只报告一次，其他来源仍可正常使用。
pub struct DeferredClassic {
    path: Option<std::path::PathBuf>,
    source: Option<ClassicSource>,
}

impl DeferredClassic {
    pub fn new(path: std::path::PathBuf) -> Self {
        Self {
            path: Some(path),
            source: None,
        }
    }
}

impl SkinSource for DeferredClassic {
    fn read(&mut self, path: &str) -> std::io::Result<Option<Vec<u8>>> {
        if let Some(dll) = self.path.take() {
            self.source = Some(ClassicSource::open(&dll).map_err(|error| {
                std::io::Error::new(error.kind(), format!("{}: {error}", dll.display()))
            })?);
        }
        match &mut self.source {
            Some(source) => source.read(path),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要同版本完整和精简资源 DLL"]
    fn classic_assemblies_have_identical_legacy_assets() {
        let mut full = ClassicSource::open(std::env::var_os("OSU_FULL_DLL").unwrap()).unwrap();
        let mut slim = ClassicSource::open(std::env::var_os("OSU_LEGACY_DLL").unwrap()).unwrap();
        assert!(full.index.contains_key("hitcircle@2x.png"));
        assert_eq!(full.index.len(), slim.index.len());
        for path in full.index.keys().cloned().collect::<Vec<_>>() {
            let bytes = full.read(&path).unwrap().unwrap();
            assert!(
                slim.read(&path)
                    .unwrap()
                    .is_some_and(|other| other == bytes),
                "{path}"
            );
        }
    }
}
