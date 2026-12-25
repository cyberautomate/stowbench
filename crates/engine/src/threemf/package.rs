//! Unpacks the zip archive that a 3MF is made of.

use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::rc::Rc;

use zip::ZipArchive;
use zip::result::ZipError;

use super::xml;
use crate::open::OpenError;
use crate::progress::{Progress, expect_memory};

/// Model files shrink to about a tenth of their size. Files made to fill up a
/// computer shrink a thousand times.
const MOST_GROWTH: u64 = 100;
/// Small files may shrink a lot without being a danger.
const ALWAYS_ALLOWED: u64 = 100 * 1024 * 1024;

pub struct Package {
    archive: ZipArchive<BufReader<File>>,
    /// How many more bytes may be unpacked, over the whole archive.
    allowance: Rc<Cell<u64>>,
    progress: Progress,
    /// How many bytes there are to unpack, and how many of them are done.
    total: usize,
    done: Rc<Cell<usize>>,
}

impl Package {
    pub fn open(mut file: File, progress: Progress) -> Result<Self, OpenError> {
        let length = file.metadata().map_err(OpenError::Unreadable)?.len();
        if length == 0 {
            return Err(OpenError::Empty);
        }
        let mut start = [0; 2];
        let is_zip = file.read_exact(&mut start).is_ok() && &start == b"PK";
        let archive = ZipArchive::new(BufReader::new(file)).map_err(|error| match error {
            ZipError::Io(error) if error.kind() != io::ErrorKind::UnexpectedEof => {
                OpenError::Unreadable(error)
            }
            // The list of what is inside is at the end of the file.
            _ if is_zip => OpenError::Unfinished,
            _ => OpenError::WrongType,
        })?;
        let allowance = length.saturating_mul(MOST_GROWTH).max(ALWAYS_ALLOWED);
        let mut package = Self {
            archive,
            allowance: Rc::new(Cell::new(allowance)),
            progress,
            total: 0,
            done: Rc::default(),
        };
        // The models are by far the largest pieces.
        for index in 0..package.archive.len() {
            if let Ok(entry) = package.archive.by_index_raw(index)
                && let Ok(name) = entry.name()
                && name.to_ascii_lowercase().ends_with(".model")
            {
                let size = usize::try_from(entry.size()).unwrap_or(usize::MAX);
                package.total = package.total.saturating_add(size);
            }
        }
        // A model takes less memory than its text.
        let needed = u64::try_from(package.total)
            .unwrap_or(u64::MAX)
            .min(allowance);
        expect_memory(usize::try_from(needed).unwrap_or(usize::MAX))
            .map_err(OpenError::Unreadable)?;
        Ok(package)
    }

    /// The name of the file that lists what to print.
    pub fn main_model(&mut self) -> Result<String, OpenError> {
        let named = if self.contains("_rels/.rels") {
            self.read("_rels/.rels", xml::read_main_model)?
        } else {
            None
        };
        Ok(named.unwrap_or_else(|| "3D/3dmodel.model".to_owned()))
    }

    pub fn contains(&self, name: &str) -> bool {
        self.find(name).is_some()
    }

    /// Unpacks one file from the archive while `reader` reads it.
    pub fn read<T>(
        &mut self,
        name: &str,
        reader: impl FnOnce(&mut dyn BufRead) -> Result<T, xml::Damaged>,
    ) -> Result<T, OpenError> {
        let index = self
            .find(name)
            .ok_or_else(|| OpenError::MissingPiece(name.to_owned()))?;
        let entry = self.archive.by_index(index).map_err(|error| match error {
            ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => OpenError::Locked,
            _ => OpenError::DamagedPiece(name.to_owned()),
        })?;
        let limited = Limited {
            inner: entry,
            allowance: Rc::clone(&self.allowance),
            progress: self.progress.clone(),
            total: self.total,
            done: Rc::clone(&self.done),
        };
        reader(&mut BufReader::new(limited)).map_err(|xml::Damaged| {
            if self.allowance.get() == 0 {
                OpenError::Suspicious
            } else {
                OpenError::DamagedPiece(name.to_owned())
            }
        })
    }

    /// Names in a 3MF may start with a slash, and may differ in capitals.
    fn find(&self, name: &str) -> Option<usize> {
        let name = name.trim_start_matches('/');
        self.archive.index_for_name(name).or_else(|| {
            (0..self.archive.len()).find(|&index| {
                matches!(
                    self.archive.name_for_index(index),
                    Some(Ok(other)) if other.trim_start_matches('/').eq_ignore_ascii_case(name)
                )
            })
        })
    }
}

/// Stops with an error when the allowance is used up, or the job is cancelled.
struct Limited<R> {
    inner: R,
    allowance: Rc<Cell<u64>>,
    progress: Progress,
    total: usize,
    done: Rc<Cell<usize>>,
}

impl<R: Read> Read for Limited<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buffer)?;
        let left = self.allowance.get().saturating_sub(count as u64);
        self.allowance.set(left);
        if left == 0 {
            return Err(io::Error::other("unpacked too much"));
        }
        self.done.set(self.done.get() + count);
        self.progress.at(self.done.get(), self.total)?;
        Ok(count)
    }
}
