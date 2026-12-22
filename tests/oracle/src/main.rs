// SPDX-License-Identifier: GPL-3.0-only
//! Independent in-memory fixtures. No paths are taken from the filesystem.
use std::io::{Read, Write};
use tar::{Archive, Builder, EntryType, Header};

fn number(out: &mut Vec<u8>, n: u64) {
    out.extend(n.to_le_bytes());
}
fn blob(out: &mut Vec<u8>, xs: &[u8]) {
    number(out, xs.len() as u64);
    out.extend(xs);
}

fn main() {
    let mut out = std::io::stdout().lock();
    for seed in 0..=64usize {
        let mut builder = Builder::new(Vec::new());
        let count = if seed == 0 { 0 } else { 7 };
        for j in 0..count {
            let mut h = Header::new_ustar();
            let path = match j {
                0 => format!("folder{seed}"),
                1 => format!("{}/{}", "x".repeat(110 + seed % 45), "y".repeat(100)),
                2 => "z".repeat(100),
                3 => "rép/資料".to_owned(),
                _ => format!("folder{seed}/f{}", j % 2),
            };
            let n = [0, 1, 511, 512, 513, 1024, seed * 29 % 1800][j];
            let data: Vec<u8> = (0..n).map(|i| (i * 23 + seed + j) as u8).collect();
            h.set_path(path).unwrap();
            h.set_entry_type(if j == 0 {
                EntryType::Directory
            } else {
                EntryType::Regular
            });
            h.set_size(n as u64);
            h.set_mode(0o600 + seed as u32);
            h.set_uid((seed * 31) as u64);
            h.set_gid((seed * j) as u64);
            h.set_mtime(8589934591 - seed as u64);
            h.set_cksum();
            builder.append(&h, &data[..]).unwrap();
        }
        let bytes = builder.into_inner().unwrap();
        let mut archive = Archive::new(&bytes[..]);
        let mut record = vec![];
        blob(&mut record, &bytes);
        number(&mut record, count as u64);
        let mut actual = 0;
        for e in archive.entries().unwrap() {
            let mut e = e.unwrap();
            let h = e.header();
            for x in [
                e.raw_header_position(),
                e.raw_file_position(),
                e.size(),
                h.entry_type().as_byte() as u64,
                h.mode().unwrap() as u64,
                h.uid().unwrap(),
                h.gid().unwrap(),
                h.mtime().unwrap(),
                h.cksum().unwrap() as u64,
            ] {
                number(&mut record, x);
            }
            blob(&mut record, &e.path_bytes());
            let mut data = vec![];
            e.read_to_end(&mut data).unwrap();
            blob(&mut record, &data);
            actual += 1;
        }
        assert_eq!(actual, count);
        out.write_all(&record).unwrap();
    }
}
