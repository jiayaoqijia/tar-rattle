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

const META_MAX: usize = 1_048_576;

#[derive(Default)]
struct Metadata {
    path: Option<Vec<u8>>,
    link: Option<Vec<u8>>,
    size: Option<usize>,
    uid: Option<usize>,
    gid: Option<usize>,
    pax: Option<Vec<u8>>,
}
impl Metadata {
    fn pending(&self) -> bool {
        self.path.is_some() || self.link.is_some() || self.pax.is_some()
    }
    fn check(&self, kind: u8) -> io::Result<()> {
        let ok = match kind {
            b'L' => self.path.is_none() && self.pax.is_none(),
            b'K' => self.link.is_none() && self.pax.is_none(),
            b'x' => !self.pending(),
            _ => false,
        };
        if ok {
            Ok(())
        } else {
            Err(invalid())
        }
    }
    fn record(&mut self, kind: u8, bytes: Vec<u8>) -> io::Result<()> {
        self.check(kind)?;
        if kind != b'x' {
            let name = tar_extended::long(&bytes, META_MAX)
                .ok_or_else(invalid)?
                .to_vec();
            if kind == b'L' {
                self.path = Some(name);
            } else {
                self.link = Some(name);
            }
            return Ok(());
        }
        let mut rest = bytes.as_slice();
        let mut seen = std::collections::BTreeSet::new();
        while !rest.is_empty() {
            if seen.len() >= 128 {
                return Err(invalid());
            }
            let (k, eq, end) = tar_pax::read(rest).ok_or_else(invalid)?;
            let key = &rest[k..eq];
            let val = &rest[eq + 1..end - 1];
            if !seen.insert(key) {
                return Err(invalid());
            }
            match key {
                b"path" => self.path = Some(val.to_vec()),
                b"linkpath" => self.link = Some(val.to_vec()),
                b"size" => self.size = Some(tar_pax::decimal(val).ok_or_else(invalid)?),
                b"uid" | b"gid" => {
                    let id = tar_pax::decimal(val).ok_or_else(invalid)?;
                    if id >= 1 << 62 {
                        return Err(invalid());
                    }
                    if key == b"uid" {
                        self.uid = Some(id);
                    } else {
                        self.gid = Some(id);
                    }
                }
                // These keys remain available verbatim through pax_bytes.
                b"mtime" | b"atime" | b"ctime" | b"uname" | b"gname" | b"comment" => {}
                _ => return Err(invalid()),
            }
            rest = &rest[end..];
        }
        self.pax = Some(bytes);
        Ok(())
    }
}

pub struct Archive<R> {
    reader: R,
    cursor: tar_stream::Archive,
    failed: bool,
    extensions: Option<usize>,
    next_offset: usize,
}

pub struct Entry<'a, R> {
    archive: &'a mut Archive<R>,
    raw: [u8; 512],
    size: usize,
    kind: u8,
    gnu: bool,
    meta: Metadata,
    offset: usize,
}

impl<R: Read> Archive<R> {
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            cursor: tar_stream::Archive::new(),
            failed: false,
            extensions: None,
            next_offset: 0,
        }
    }

    /// Opt into GNU and ustar records, links and bounded local metadata.
    /// The per-member limit counts extension bodies including long-name NULs.
    pub fn with_extensions(reader: R, metadata_limit: usize) -> Self {
        Self {
            extensions: Some(metadata_limit.min(META_MAX)),
            ..Self::new(reader)
        }
    }

    fn advance(&mut self, size: usize) -> io::Result<()> {
        self.next_offset = self
            .next_offset
            .checked_add(512)
            .and_then(|v| v.checked_add(size))
            .and_then(|v| v.checked_add(tar_fields::padding(size)))
            .ok_or_else(invalid)?;
        Ok(())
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
        let mut meta = Metadata::default();
        let mut left = self.extensions.unwrap_or(0);
        loop {
            let (phase, body, pad) = self.cursor.status();
            let n = if body != 0 {
                body.min(512)
            } else if pad != 0 {
                pad
            } else {
                512
            };
            self.reader.read_exact(&mut raw[..n])?;
            let offset = self.next_offset;
            if self.extensions.is_some()
                && phase == 0
                && body == 0
                && pad == 0
                && !tar_fields::zeros(&raw)
            {
                let (kind, size, gnu) = self
                    .cursor
                    .admit(&raw, meta.size, left)
                    .ok_or_else(invalid)?;
                self.advance(size)?;
                if tar_extended::meta(kind) {
                    meta.check(kind)?;
                    left = left.checked_sub(size).ok_or_else(invalid)?;
                    let mut bytes = vec![0; size];
                    self.reader.read_exact(&mut bytes)?;
                    if self.cursor.next(&bytes, false) != (3, size, 0, 0) {
                        return Err(invalid());
                    }
                    meta.record(kind, bytes)?;
                    continue;
                }
                let linked = matches!(kind, b'1' | b'2');
                if linked {
                    if meta.link.is_none()
                        && tar_extended::name(&raw, true)
                            .ok_or_else(invalid)?
                            .is_empty()
                    {
                        return Err(invalid());
                    }
                } else if meta.link.is_some() {
                    return Err(invalid());
                }
                self.failed = false;
                return Ok(Some(Entry {
                    archive: self,
                    raw,
                    size,
                    kind,
                    gnu,
                    meta,
                    offset,
                }));
            }
            let (tag, used, size, kind) = self.cursor.next(&raw[..n], false);
            if n != used {
                return Err(invalid());
            }
            match tag {
                2 => {
                    self.advance(size)?;
                    self.failed = false;
                    return Ok(Some(Entry {
                        archive: self,
                        raw,
                        size,
                        kind,
                        gnu: false,
                        meta,
                        offset,
                    }));
                }
                3 | 4 => continue,
                5 if !meta.pending() => continue,
                6 if !meta.pending() => {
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
    pub fn is_gnu(&self) -> bool {
        self.gnu
    }
    pub fn raw_header_position(&self) -> usize {
        self.offset
    }
    pub fn raw_file_position(&self) -> usize {
        self.offset + 512
    }
    /// The on-wire header, without applying PAX overrides.
    pub fn header(&self) -> &[u8; 512] {
        &self.raw
    }
    pub fn pax_bytes(&self) -> Option<&[u8]> {
        self.meta.pax.as_deref()
    }
    /// Mode, effective uid, effective gid, and raw integral header mtime.
    pub fn attributes(&self) -> (Option<usize>, Option<usize>, Option<usize>, Option<usize>) {
        let raw = if self.archive.extensions.is_some() {
            tar_extended::attributes(&self.raw)
        } else {
            tar_header::attributes(&self.raw)
        };
        let (mode, uid, gid, time) = raw.expect("complete header");
        (mode, self.meta.uid.or(uid), self.meta.gid.or(gid), time)
    }
    pub fn path_bytes(&self) -> Vec<u8> {
        if let Some(name) = &self.meta.path {
            return name.clone();
        }
        if self.gnu {
            tar_extended::name(&self.raw, false)
                .expect("complete header")
                .to_vec()
        } else {
            tar_header::path(&self.raw).expect("complete header")
        }
    }
    pub fn link_name_bytes(&self) -> Option<&[u8]> {
        if !matches!(self.kind, b'1' | b'2') {
            return None;
        }
        self.meta
            .link
            .as_deref()
            .or_else(|| tar_extended::name(&self.raw, true))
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

/// Canonical numeric fields. Mode and checksum are always octal.
#[derive(Debug, Clone, Copy)]
pub struct Attributes {
    pub mode: usize,
    pub uid: usize,
    pub gid: usize,
    pub mtime: usize,
}

fn stamp(
    mut h: [u8; 512],
    kind: u8,
    size: usize,
    attrs: Attributes,
    gnu: bool,
) -> io::Result<[u8; 512]> {
    h[100..108].copy_from_slice(&tar_encode::narrow(attrs.mode, false).ok_or_else(state_error)?);
    h[108..116].copy_from_slice(&tar_encode::narrow(attrs.uid, gnu).ok_or_else(state_error)?);
    h[116..124].copy_from_slice(&tar_encode::narrow(attrs.gid, gnu).ok_or_else(state_error)?);
    h[124..136].copy_from_slice(&tar_encode::wide(size, gnu).ok_or_else(state_error)?);
    h[136..148].copy_from_slice(&tar_encode::wide(attrs.mtime, gnu).ok_or_else(state_error)?);
    h[156] = kind;
    h[257..265].copy_from_slice(if gnu { b"ustar  \0" } else { b"ustar\x0000" });
    let sum = tar_fields::checksum(&h).ok_or_else(invalid)?;
    h[148..156].copy_from_slice(&tar_encode::narrow(sum, false).ok_or_else(invalid)?);
    Ok(h)
}

fn ordinary(path: &[u8]) -> bool {
    !path.contains(&0)
        && path
            .split(|&b| b == b'/')
            .all(|p| !p.is_empty() && p != b"." && p != b"..")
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
    if path.len() > 256 || (dir && size != 0) || !ordinary(path) {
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
    stamp(
        h,
        if dir { b'5' } else { b'0' },
        size,
        Attributes {
            mode,
            uid,
            gid,
            mtime,
        },
        false,
    )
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

/// Physical descriptor record used before a GNU path or link longer than 100 bytes.
fn descriptor(label: &[u8], kind: u8) -> io::Result<Option<[u8; 512]>> {
    if label.len() <= 100 {
        return Ok(None);
    }
    let mut h = [0; 512];
    h[..13].copy_from_slice(b"././@LongLink");
    let attrs = Attributes {
        mode: 0o644,
        uid: 0,
        gid: 0,
        mtime: 0,
    };
    Ok(Some(stamp(h, kind, label.len() + 1, attrs, true)?))
}

impl<W: Write> Builder<W> {
    fn extended_record(&mut self, record: &[u8]) -> io::Result<()> {
        if self.failed || !self.budget.begin_extended(record) {
            return Err(state_error());
        }
        self.emit(record)
    }

    /// Start a GNU regular file, directory, hard link or symlink. Type bytes
    /// are b'0', b'5', b'1' and b'2'. Links and directories require size zero.
    /// Continue the body with write_chunk and close each member with end.
    pub fn begin_gnu(
        &mut self,
        path: &[u8],
        kind: u8,
        link: Option<&[u8]>,
        size: usize,
        attrs: Attributes,
    ) -> io::Result<()> {
        if self.failed
            || self.budget.status().0 != 0
            || !matches!(kind, b'0' | b'1' | b'2' | b'5')
            || matches!(kind, b'1' | b'2') != link.is_some()
            || tar_extended::size(kind, size, None, 0).is_none()
            || path.len() >= META_MAX
            || !ordinary(path)
            || link.is_some_and(|s| s.len() >= META_MAX || !ordinary(s))
        {
            return Err(state_error());
        }
        let target = link.unwrap_or_default();
        let cost = |s: &[u8]| if s.len() <= 100 { 0 } else { s.len() + 1 };
        if cost(path) + cost(target) > META_MAX {
            return Err(state_error());
        }

        // Check both names and every numeric field before emitting any prefix.
        let long_name = descriptor(path, b'L')?;
        let long_link = descriptor(target, b'K')?;
        let mut h = [0; 512];
        let n = path.len().min(100);
        h[..n].copy_from_slice(&path[..n]);
        if target.len() <= 100 {
            h[157..157 + target.len()].copy_from_slice(target);
        }
        let member = stamp(h, kind, size, attrs, true)?;
        for (record, label) in [(long_name, path), (long_link, target)] {
            if let Some(record) = record {
                self.extended_record(&record)?;
                self.write_chunk(label)?;
                self.write_chunk(&[0])?;
                self.end()?;
            }
        }
        self.extended_record(&member)
    }
}
