// SPDX-License-Identifier: GPL-3.0-only
//! Blocking I/O adapters over the checked record and byte-budget machines.
//! Paths are opaque bytes. This module does not perform extraction.
use std::io::{self, ErrorKind, Read, Write};

fn invalid() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "unsupported or malformed tar record",
    )
}
fn state_error() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidInput,
        "invalid tar stream state or length",
    )
}

pub struct Archive<R> {
    reader: R,
    cursor: tar_stream::Archive,
    failed: bool,
}

pub struct Entry<'a, R> {
    archive: &'a mut Archive<R>,
    raw: [u8; 512],
    size: usize,
    kind: u8,
}

impl<R: Read> Archive<R> {
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            cursor: tar_stream::Archive::new(),
            failed: false,
        }
    }

    /// Skip any unread data and padding, then borrow the next entry.
    /// Requires two terminal records and leaves the following bytes unread.
    pub fn next_entry(&mut self) -> io::Result<Option<Entry<'_, R>>> {
        if self.failed {
            return Err(state_error());
        }
        if self.cursor.status().0 == 2 {
            return Ok(None);
        }
        self.failed = true;
        let mut raw = [0; 512];
        loop {
            let (_, body, pad) = self.cursor.status();
            let n = if body != 0 {
                body.min(512)
            } else if pad != 0 {
                pad
            } else {
                512
            };
            self.reader.read_exact(&mut raw[..n])?;
            let (tag, used, size, kind) = self.cursor.next(&raw[..n], false);
            if n != used {
                return Err(invalid());
            }
            match tag {
                2 => {
                    self.failed = false;
                    return Ok(Some(Entry {
                        archive: self,
                        raw,
                        size,
                        kind,
                    }));
                }
                3..=5 => continue,
                6 => {
                    self.failed = false;
                    return Ok(None);
                }
                _ => return Err(invalid()),
            }
        }
    }

    /// Recover the underlying stream at its actual read position.
    pub fn into_inner(self) -> R {
        self.reader
    }
}

impl<R> Entry<'_, R> {
    pub fn size(&self) -> usize {
        self.size
    }
    pub fn kind(&self) -> u8 {
        self.kind
    }
    pub fn header(&self) -> &[u8; 512] {
        &self.raw
    }
    pub fn path_bytes(&self) -> Vec<u8> {
        tar_header::path(&self.raw).expect("complete header")
    }
}

impl<R: Read> Read for Entry<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let archive = &mut *self.archive;
        if archive.failed {
            return Err(state_error());
        }
        let len = out.len().min(archive.cursor.status().1);
        if len == 0 {
            return Ok(0);
        }
        let n = archive.reader.read(&mut out[..len])?;
        if n == 0 {
            archive.failed = true;
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "truncated tar body",
            ));
        }
        if n > len || archive.cursor.next(&out[..n], false) != (3, n, 0, 0) {
            archive.failed = true;
            return Err(invalid());
        }
        Ok(n)
    }
}

/// Encode a fixed-width octal field, rejecting values that do not fit.
fn put(field: &mut [u8], mut n: usize) -> io::Result<()> {
    let (last, digits) = field.split_last_mut().ok_or_else(invalid)?;
    *last = 0;
    for byte in digits.iter_mut().rev() {
        *byte = b'0' + (n % 8) as u8;
        n /= 8;
    }
    if n == 0 {
        Ok(())
    } else {
        Err(state_error())
    }
}

/// Produce a canonical ustar record with explicit metadata.
/// Accept a nonempty relative byte path with ordinary components only.
pub fn header(
    path: &[u8],
    dir: bool,
    size: usize,
    mode: usize,
    uid: usize,
    gid: usize,
    mtime: usize,
) -> io::Result<[u8; 512]> {
    if path.len() > 256
        || path.contains(&0)
        || (dir && size != 0)
        || path
            .split(|&b| b == b'/')
            .any(|p| p.is_empty() || p == b"." || p == b"..")
    {
        return Err(state_error());
    }
    let mut h = [0; 512];
    let name = if path.len() > 100 {
        let i = path
            .iter()
            .enumerate()
            .rev()
            .find(|(i, b)| *i <= 155 && **b == b'/' && path.len() - i - 1 <= 100)
            .map(|(i, _)| i)
            .ok_or_else(state_error)?;
        h[345..345 + i].copy_from_slice(&path[..i]);
        &path[i + 1..]
    } else {
        path
    };
    h[..name.len()].copy_from_slice(name);
    put(&mut h[100..108], mode)?;
    put(&mut h[108..116], uid)?;
    put(&mut h[116..124], gid)?;
    put(&mut h[124..136], size)?;
    put(&mut h[136..148], mtime)?;
    h[156] = if dir { b'5' } else { b'0' };
    h[257..265].copy_from_slice(b"ustar\x0000");
    let sum = tar_fields::checksum(&h).ok_or_else(invalid)?;
    put(&mut h[148..156], sum)?;
    Ok(h)
}

pub struct Builder<W> {
    writer: W,
    budget: tar_build::Builder,
    failed: bool,
}

impl<W: Write> Builder<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            budget: tar_build::Builder::new(),
            failed: false,
        }
    }
    fn emit(&mut self, data: &[u8]) -> io::Result<()> {
        self.failed = true;
        self.writer.write_all(data)?;
        self.failed = false;
        Ok(())
    }
    pub fn begin(&mut self, header: &[u8]) -> io::Result<()> {
        if self.failed || !self.budget.begin(header) {
            return Err(state_error());
        }
        self.emit(header)
    }
    pub fn write_chunk(&mut self, body: &[u8]) -> io::Result<()> {
        if self.failed || !self.budget.write(body) {
            return Err(state_error());
        }
        self.emit(body)
    }
    pub fn end(&mut self) -> io::Result<()> {
        if self.failed {
            return Err(state_error());
        }
        let pad = self.budget.end().ok_or_else(state_error)?;
        self.emit(&[0; 512][..pad])
    }
    pub fn finish(&mut self) -> io::Result<()> {
        if self.failed {
            return Err(state_error());
        }
        let n = self.budget.finish().ok_or_else(state_error)?;
        self.emit(&[0; 1024][..n])
    }
    pub fn into_inner(mut self) -> io::Result<W> {
        self.finish()?;
        Ok(self.writer)
    }
}
