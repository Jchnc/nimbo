//! The `FileGroupDescriptorW` clipboard format: the list of files a drop
//! target is told about before it asks for any content.

use std::io;
use std::mem::size_of;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::UI::Shell::{
    FD_ATTRIBUTES, FD_FILESIZE, FD_PROGRESSUI, FD_WRITESTIME, FILEDESCRIPTORW,
};

use super::{DragItem, ItemKind, MAX_PATH_UNITS};

/// Seconds between 1601-01-01 (`FILETIME`'s epoch) and 1970-01-01.
const UNIX_TO_FILETIME_SECS: i64 = 11_644_473_600;
/// `FILETIME` ticks (100 ns) per second.
const FILETIME_TICKS_PER_SEC: i64 = 10_000_000;

/// The bytes of a `FILEGROUPDESCRIPTORW` listing `items`.
///
/// Fails when a path is too long for the fixed-size name field.
pub(super) fn group_descriptor(items: &[DragItem]) -> io::Result<Vec<u8>> {
    let count = u32::try_from(items.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "too many files"))?;
    let mut bytes =
        Vec::with_capacity(size_of::<u32>() + items.len() * size_of::<FILEDESCRIPTORW>());
    bytes.extend_from_slice(&count.to_le_bytes());
    for item in items {
        let descriptor = descriptor(item)?;
        // SAFETY: `FILEDESCRIPTORW` is plain old data, so viewing it as bytes
        // is sound; it is `repr(packed)`, so the copy reads from a local.
        let raw = unsafe {
            std::slice::from_raw_parts(
                (&raw const descriptor).cast::<u8>(),
                size_of::<FILEDESCRIPTORW>(),
            )
        };
        bytes.extend_from_slice(raw);
    }
    Ok(bytes)
}

fn descriptor(item: &DragItem) -> io::Result<FILEDESCRIPTORW> {
    let mut descriptor = FILEDESCRIPTORW::default();
    // Shell paths separate components with backslashes.
    let name: Vec<u16> = item.path.replace('/', "\\").encode_utf16().collect();
    if name.len() > MAX_PATH_UNITS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("the path {:?} is too long", item.path),
        ));
    }
    let mut flags = FD_ATTRIBUTES.0 | FD_PROGRESSUI.0;
    match item.kind {
        ItemKind::Folder => descriptor.dwFileAttributes = FILE_ATTRIBUTE_DIRECTORY.0,
        ItemKind::File { size } => {
            descriptor.dwFileAttributes = FILE_ATTRIBUTE_NORMAL.0;
            if let Some(size) = size {
                flags |= FD_FILESIZE.0;
                descriptor.nFileSizeHigh = (size >> 32) as u32;
                descriptor.nFileSizeLow = size as u32;
            }
        }
    }
    if let Some(seconds) = item.modified_unix {
        flags |= FD_WRITESTIME.0;
        descriptor.ftLastWriteTime = filetime(seconds);
    }
    descriptor.dwFlags = flags as u32;
    let mut file_name = [0u16; 260];
    file_name[..name.len()].copy_from_slice(&name);
    descriptor.cFileName = file_name;
    Ok(descriptor)
}

fn filetime(unix_seconds: i64) -> FILETIME {
    let ticks = unix_seconds
        .saturating_add(UNIX_TO_FILETIME_SECS)
        .saturating_mul(FILETIME_TICKS_PER_SEC)
        .max(0) as u64;
    FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size: Option<u64>) -> DragItem {
        DragItem {
            path: path.to_owned(),
            kind: ItemKind::File { size },
            modified_unix: Some(0),
        }
    }

    fn read_descriptor(bytes: &[u8], index: usize) -> FILEDESCRIPTORW {
        let start = size_of::<u32>() + index * size_of::<FILEDESCRIPTORW>();
        // SAFETY: the test buffers were produced by `group_descriptor`.
        unsafe {
            bytes[start..]
                .as_ptr()
                .cast::<FILEDESCRIPTORW>()
                .read_unaligned()
        }
    }

    fn name_of(descriptor: &FILEDESCRIPTORW) -> String {
        let units = descriptor.cFileName;
        let end = units
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(units.len());
        String::from_utf16_lossy(&units[..end])
    }

    #[test]
    fn lists_files_and_folders_with_shell_paths() {
        let items = [
            DragItem {
                path: "photos".to_owned(),
                kind: ItemKind::Folder,
                modified_unix: None,
            },
            file("photos/a.jpg", Some((1 << 32) + 7)),
        ];
        let bytes = group_descriptor(&items).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
        assert_eq!(
            bytes.len(),
            size_of::<u32>() + 2 * size_of::<FILEDESCRIPTORW>()
        );

        let folder = read_descriptor(&bytes, 0);
        assert_eq!(name_of(&folder), "photos");
        assert_eq!({ folder.dwFileAttributes }, FILE_ATTRIBUTE_DIRECTORY.0);
        assert_eq!({ folder.dwFlags } & FD_FILESIZE.0 as u32, 0);

        let jpg = read_descriptor(&bytes, 1);
        assert_eq!(name_of(&jpg), r"photos\a.jpg");
        assert_ne!({ jpg.dwFlags } & FD_FILESIZE.0 as u32, 0);
        assert_eq!(({ jpg.nFileSizeHigh }, { jpg.nFileSizeLow }), (1, 7));
    }

    #[test]
    fn omits_the_size_when_unknown() {
        let bytes = group_descriptor(&[file("doc.docx", None)]).unwrap();
        let descriptor = read_descriptor(&bytes, 0);
        assert_eq!({ descriptor.dwFlags } & FD_FILESIZE.0 as u32, 0);
    }

    #[test]
    fn rejects_paths_that_do_not_fit() {
        let long = "x".repeat(MAX_PATH_UNITS + 1);
        assert!(group_descriptor(&[file(&long, None)]).is_err());
        let fits = "x".repeat(MAX_PATH_UNITS);
        assert!(group_descriptor(&[file(&fits, None)]).is_ok());
    }

    #[test]
    fn converts_unix_time_to_filetime() {
        let epoch = filetime(0);
        let ticks = (u64::from(epoch.dwHighDateTime) << 32) | u64::from(epoch.dwLowDateTime);
        assert_eq!(ticks, 116_444_736_000_000_000);
    }
}
