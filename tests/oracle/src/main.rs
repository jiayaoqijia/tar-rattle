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
    for seed in 0..32usize {
        let mut builder = Builder::new(Vec::new());
        for j in 0..6 {
            let mut h = Header::new_gnu();
            let path = "a".repeat([1, 100, 101, 511, 512, 513, 1023, 2048][(j + seed) % 8]);
            let target = "b".repeat([2048, 1023, 513, 512, 511, 101, 100, 1][(j + seed) % 8]);
            let kind = [b'5', b'0', b'2', b'1', b'0', b'0'][j];
            let n = [0, seed * 47, 0, 0, 512, 513][j];
            h.set_entry_type(EntryType::new(kind));
            h.set_size(n as u64);
            h.set_mode(0o700 + seed as u32);
            h.set_uid([0, (1 << 21) - 1, 1 << 21, (1 << 62) - 1][seed % 4]);
            h.set_gid((seed as u64) << 32);
            h.set_mtime([0, (1 << 33) - 1, 1 << 33, u64::MAX][(seed + j) % 4]);
            if matches!(kind, b'1' | b'2') {
                builder.append_link(&mut h, path, target).unwrap();
            } else {
                builder
                    .append_data(&mut h, path, &vec![seed as u8; n][..])
                    .unwrap();
            }
        }
        emit(&mut out, builder, 6);
    }
    for seed in 0..32usize {
        let mut builder = Builder::new(Vec::new());
        for j in 0..4 {
            let mut h = Header::new_ustar();
            let path = format!("pax/{seed}/{}", "z".repeat(seed * 8 + 5));
            let target = "link".repeat(seed * 3 + 1);
            let n = [1, 0, 511 + seed, 0][j];
            let size = n.to_string();
            let uid = ((1u64 << 32) + seed as u64).to_string();
            let kind = [b'0', b'2', b'0', b'5'][j];
            let mut fields = vec![
                ("path", path.as_bytes()),
                ("size", size.as_bytes()),
                ("uid", uid.as_bytes()),
                ("gid", b"65535" as &[u8]),
                ("mtime", b"0.1234"),
            ];
            if kind == b'2' {
                fields.push(("linkpath", target.as_bytes()));
                h.set_link_name("fallback").unwrap();
            }
            builder.append_pax_extensions(fields).unwrap();
            h.set_path("fallback").unwrap();
            h.set_entry_type(EntryType::new(kind));
            h.set_mode(0o640);
            h.set_uid(5);
            h.set_gid(6);
            h.set_size(0);
            h.set_cksum();
            // The actual body length is provided by the local PAX override.
            builder.append(&h, &vec![seed as u8; n][..]).unwrap();
        }
        emit(&mut out, builder, 4);
    }
    for n in [
        0,
        1,
        7,
        8,
        (1 << 21) - 1,
        1 << 21,
        (1 << 33) - 1,
        1 << 33,
        1 << 48,
        1 << 56,
        (1 << 62) - 1,
        1 << 63,
        u64::MAX,
    ] {
        let mut h = Header::new_gnu();
        h.set_size(n);
        h.set_uid(n.min((1 << 62) - 1));
        let mut row = vec![];
        number(&mut row, h.size().unwrap());
        number(&mut row, h.uid().unwrap());
        row.extend(&h.as_bytes()[124..136]);
        row.extend(&h.as_bytes()[108..116]);
        out.write_all(&row).unwrap();
    }
}

fn emit(out: &mut impl Write, builder: Builder<Vec<u8>>, count: usize) {
    let raw = builder.into_inner().unwrap();
    let mut archive = Archive::new(&raw[..]);
    let mut row = vec![];
    blob(&mut row, &raw);
    number(&mut row, count as u64);
    let mut seen = 0;
    for e in archive.entries().unwrap() {
        let mut e = e.unwrap();
        let h = e.header();
        for n in [
            e.raw_header_position(),
            e.raw_file_position(),
            e.size(),
            h.entry_type().as_byte() as u64,
            h.mode().unwrap() as u64,
            h.uid().unwrap(),
            h.gid().unwrap(),
            h.mtime().unwrap(),
        ] {
            number(&mut row, n);
        }
        blob(&mut row, &e.path_bytes());
        blob(&mut row, e.link_name_bytes().as_deref().unwrap_or_default());
        let mut data = vec![];
        e.read_to_end(&mut data).unwrap();
        blob(&mut row, &data);
        seen += 1;
    }
    assert_eq!(seen, count);
    out.write_all(&row).unwrap();
}
