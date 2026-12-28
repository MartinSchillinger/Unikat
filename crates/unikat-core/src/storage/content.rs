//! The content of a file on its way to another place.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::{Checksum, ChecksumKind};
use crate::quick_xor::QuickXor;
use crate::{Error, Result};

/// So many bytes are read between two looks at whether to stop.
pub(crate) const PIECE: usize = 256 * 1024;

type Check = Box<dyn Fn(&File) -> Result<()> + Send + Sync>;

/// The content of a file that was found. It can be read several times, but
/// not at the same time.
#[derive(Clone)]
pub struct Content(Arc<Inner>);

struct Inner {
    file: Mutex<File>,
    size: u64,
    /// Whether the content is still the one that was found.
    check: Check,
}

/// The checksums of a content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sums {
    pub quick_xor: [u8; 20],
    pub blake3: [u8; 32],
}

impl Sums {
    pub fn get(&self, kind: ChecksumKind) -> Checksum {
        match kind {
            ChecksumKind::QuickXor => Checksum::QuickXor(self.quick_xor),
            ChecksumKind::Blake3 => Checksum::Blake3(self.blake3),
        }
    }
}

impl Content {
    /// The content of this file, which has `size` bytes. `check` tells after
    /// reading whether the file is still the one that was meant.
    pub fn new(file: File, size: u64, check: impl Fn(&File) -> Result<()> + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner { file: Mutex::new(file), size, check: Box::new(check) }))
    }

    pub fn size(&self) -> u64 {
        self.0.size
    }

    /// Starts to read from the beginning. Only the newest reader may be used.
    pub fn reader(&self) -> Result<Reader> {
        self.file().rewind()?;
        Ok(Reader { content: self.clone(), read: 0, quick_xor: QuickXor::new(), blake3: Box::default() })
    }

    /// Reads everything only for the checksums.
    pub fn sums(&self, stop: &dyn Fn() -> bool) -> Result<Sums> {
        let mut reader = self.reader()?;
        let mut piece = vec![0; PIECE];
        while reader.read(&mut piece)? > 0 {
            if stop() {
                return Err(io::Error::from(ErrorKind::Interrupted).into());
            }
        }
        reader.finish()
    }

    fn file(&self) -> MutexGuard<'_, File> {
        self.0.file.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads a [`Content`] once. This blocks.
pub struct Reader {
    content: Content,
    read: u64,
    quick_xor: QuickXor,
    blake3: Box<blake3::Hasher>,
}

impl Reader {
    /// Fills the buffer. Only at the end there is less, and then nothing.
    pub fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
        let mut file = self.content.file();
        let mut filled = 0;
        while filled < buffer.len() {
            match file.read(&mut buffer[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        self.quick_xor.update(&buffer[..filled]);
        self.blake3.update(&buffer[..filled]);
        self.read += filled as u64;
        Ok(filled)
    }

    /// Makes sure that all of it was read, and that it is what was meant. A
    /// copy may only get its name after this.
    pub fn finish(mut self) -> Result<Sums> {
        let more = self.read(&mut [0; 1])?;
        (self.content.0.check)(&self.content.file())?;
        if more > 0 || self.read != self.content.0.size {
            return Err(Error::Internal("the content has another size than its file".into()));
        }
        Ok(Sums { quick_xor: self.quick_xor.finish(), blake3: self.blake3.finalize().into() })
    }
}
