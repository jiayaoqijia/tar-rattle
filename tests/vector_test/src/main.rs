// SPDX-License-Identifier: GPL-3.0-only
//! Replay the locked tar 0.4.47 fixture stream. No filesystem extraction.
use std::io::{Read, Write};
use tar::{header, Archive, Builder};

struct Expected<'a>(&'a [u8]);
impl<'a> Expected<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        head
    }
    fn num(&mut self) -> usize {
        usize::from_le_bytes(self.take(8).try_into().unwrap())
    }
    fn blob(&mut self) -> &'a [u8] {
        let len = self.num();
        self.take(len)
    }
}

struct Chunks<'a>(&'a [u8], usize);
impl Read for Chunks<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let len = out.len().min(self.1);
        self.0.read(&mut out[..len])
    }
}

fn compare(bytes: &[u8], expected: &mut Expected<'_>, count: usize, chunk: usize) {
    let mut reader = Archive::new(Chunks(bytes, chunk));
    let mut writer = Builder::new(Vec::new());
    let mut pos = 0;
    for _ in 0..count {
        let mut e = reader.next_entry().unwrap().unwrap();
        assert_eq!(pos, expected.num());
        assert_eq!(pos + 512, expected.num());
        let n = expected.num();
        let kind = expected.num() as u8;
        let (mode, uid, gid, time) = (
            expected.num(),
            expected.num(),
            expected.num(),
            expected.num(),
        );
        let sum = expected.num();
        let path = expected.blob();
        let data = expected.blob();
        assert_eq!((e.size(), e.kind()), (n, kind));
        assert_eq!(e.path_bytes(), path);
        assert_eq!(
            tar_header::attributes(e.header()),
            Some((Some(mode), Some(uid), Some(gid), Some(time)))
        );
        assert_eq!(tar_fields::checksum(e.header()), Some(sum));
        let h = header(path, kind == 53, n, mode, uid, gid, time).unwrap();
        assert_eq!(&h, e.header());
        writer.begin(&h).unwrap();
        let mut got = vec![];
        e.read_to_end(&mut got).unwrap();
        assert_eq!(got, data);
        assert_eq!(e.read(&mut [0]).unwrap(), 0);
        for part in data.chunks(chunk) {
            writer.write_chunk(part).unwrap();
        }
        writer.end().unwrap();
        pos += 512 + n + tar_fields::padding(n);
    }
    assert_eq!(pos + 1024, bytes.len());
    assert!(reader.next_entry().unwrap().is_none());
    assert!(reader.next_entry().unwrap().is_none());
    assert!(reader.into_inner().0.is_empty());
    writer.finish().unwrap();
    assert_eq!(writer.into_inner().unwrap(), bytes);
    let mut reader = Archive::new(Chunks(bytes, chunk));
    for _ in 0..count {
        // Dropping a partially read entry must skip its entire remainder and padding.
        let mut e = reader.next_entry().unwrap().unwrap();
        let _ = e.read(&mut [0; 2]).unwrap();
    }
    assert!(reader.next_entry().unwrap().is_none());
}

fn walk(xs: &[u8], chunk: usize) -> bool {
    let mut a = tar_stream::Archive::new();
    let mut pos = 0;
    let mut end = chunk.min(xs.len());
    loop {
        let old = a.status();
        let (kind, used, _, _) = a.next(&xs[pos..end], end == xs.len());
        assert!(used <= end - pos);
        if kind < 2 {
            assert_eq!(used, 0);
            assert_eq!(a.status(), old);
            if kind == 1 {
                return false;
            }
            assert!(end < xs.len() && end - pos < 512);
            end = (end + chunk).min(xs.len());
            continue;
        }
        assert!(used > 0);
        if kind == 2 || kind == 5 || kind == 6 {
            assert_eq!((pos % 512, used), (0, 512));
        }
        pos += used;
        if kind == 6 {
            assert_eq!(a.next(&[], true).0, 1);
            return pos == xs.len();
        }
    }
}

struct Fail(usize);
impl Write for Fail {
    fn write(&mut self, xs: &[u8]) -> std::io::Result<usize> {
        if self.0 == 0 {
            return Err(std::io::Error::other("stalled"));
        }
        let n = self.0.min(xs.len());
        self.0 -= n;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn boundaries() {
    for size in [0, 1, 511, 512, 513, usize::MAX] {
        assert_eq!(tar_fields::padding(size), (512 - (size % 512)) % 512);
    }
    for bad in [b"" as &[u8], b"/x", b"../x", b"a//b", b"a\0b", &[b'a'; 101]] {
        assert!(header(bad, false, 0, 0, 0, 0, 0).is_err());
    }
    assert!(header(b"a", false, 1 << 33, 0, 0, 0, 0).is_err());
    let h = header(b"one", false, 1, 0o644, 42, 21, 3).unwrap();
    // The framing profile treats nonessential metadata as optional.
    let mut missing = h;
    missing[100..108].fill(b'9');
    let checksum = tar_fields::checksum(&missing).unwrap();
    missing[148..155].copy_from_slice(format!("{checksum:07o}").as_bytes());
    assert_eq!(tar_header::read(&missing), Some((48, 1)));
    assert_eq!(tar_header::attributes(&missing).unwrap().0, None);
    assert_eq!(tar_fields::octal(b" 17  "), Some(15));
    assert_eq!(tar_fields::octal(b" 17\0ignored"), Some(15));
    assert_eq!(tar_fields::octal(b" 1 7 "), None);
    let mut w = Builder::new(Vec::new());
    assert!(w.write_chunk(&[1]).is_err());
    w.begin(&h).unwrap();
    assert!(w.begin(&h).is_err());
    assert!(w.finish().is_err());
    assert!(w.end().is_err());
    assert!(w.write_chunk(&[1, 2]).is_err());
    w.write_chunk(&[9]).unwrap();
    w.end().unwrap();
    w.finish().unwrap();
    assert!(w.begin(&h).is_err());
    let xs = w.into_inner().unwrap();
    assert_eq!(xs.len(), 2048);
    for i in 0..xs.len() {
        assert!(!walk(&xs[..i], 4096), "prefix {i}");
    }
    for i in 0..512 {
        let mut bad = xs.clone();
        bad[i] ^= 1;
        assert!(!walk(&bad, 512), "header at {i}");
    }
    for i in [513, 1023, 1024, 1535, 1536, 2047] {
        let mut bad = xs.clone();
        bad[i] = 1;
        assert!(!walk(&bad, 127));
    }
    let mut w = Builder::new(Fail(7));
    assert!(w.begin(&h).is_err());
    assert!(w.finish().is_err());
    let mut src = Archive::new(&xs[..512]);
    assert!(src.next_entry().unwrap().unwrap().read(&mut [0]).is_err());
    assert!(src.next_entry().is_err());
    let mut extra = xs;
    extra.extend([3, 2, 1]);
    let mut src = Archive::new(&extra[..]);
    assert!(src.next_entry().unwrap().is_some());
    assert!(src.next_entry().unwrap().is_none());
    assert_eq!(src.into_inner(), &[3, 2, 1]);
}

fn main() {
    let bytes = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let mut wire = Expected(&bytes);
    let mut passed = 0;
    for _ in 0..65 {
        let raw = wire.blob();
        let count = wire.num();
        let start = wire.0;
        for step in [1, 2, 17, 127, 511, 512, 513, 1023, 1024, 4096, 16384] {
            wire = Expected(start);
            compare(raw, &mut wire, count, step);
            assert!(walk(raw, step));
            passed += 1;
        }
    }
    assert!(wire.0.is_empty());
    boundaries();
    assert_eq!(passed, 715);
    println!("{passed} passed, 0 failed (65 archives x 11 chunk schedules)");
}
