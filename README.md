<img src="docs/logo.svg" width="88" alt="Tar records flowing from a tape reel">

# tar-rattle

Incremental ustar archive reading and writing over blocking Rust streams, with Rattle proofs for
header decoding, record alignment and byte accounting. A partial port of
[tar 0.4.47](https://crates.io/crates/tar/0.4.47) with a distinct API.

**Private research checkpoint.** The port and Rattle compiler are unaudited. Use controlled
inputs. No filesystem extraction, path safety guarantee or compression. Reads support only
plain ustar regular files and directories, unsigned checksums, octal sizes, zero-filled
padding and two terminal zero records. GNU, sparse, PAX, links, devices, legacy encodings
and binary numbers are outside this profile. The reference crate accepts some archives
this checker rejects, including streams with no end markers.

## Incremental reading

Use one `tar::Archive::new(reader)` and repeatedly call `next_entry()?`. The returned
entry borrows the archive and implements `Read`. Copy payload bytes into a fixed-size
buffer until EOF, or drop the entry. The next call skips the unread body and padding.
`kind()` gives the raw type byte, `size()` the declared body size, `path_bytes()` the
prefix and name joined as bytes, and `header()` the raw 512-byte record. Names are
untrusted labels. A stream error can arrive after some entries have been delivered.
`into_inner()` returns the stream at its actual position. Trailing bytes after the
two zero records remain unread.

For direct control use `tar_stream::Archive::next(xs, eof)` with the unread suffix. It
returns the event tag, consumed byte count, declared size and type byte. Size and type
are meaningful only for a header. Remove exactly the consumed prefix after each event.
When more bytes are needed, append them to the retained suffix of at most 511 bytes.
After indicating EOF keep calling with EOF set until an end or error event arrives.

| Tag | Event | Consumed |
|---|---|---|
| 0 | Need input | 0 |
| 1 | Invalid, unsupported, truncated or already ended | 0 |
| 2 | Entry header | 512 |
| 3 | Body bytes | Available prefix up to body end |
| 4 | Zero padding | Available prefix up to next record |
| 5 | First end marker | 512 |
| 6 | Archive end | 512 |

```mermaid
flowchart LR
    H[Header] --> B[Body chunks]
    B --> P[Padding]
    P --> H
    H --> Z[Zero record]
    Z --> E[Second zero record]
```

## Incremental writing

Pass a blocking `Write` to `tar::Builder::new`. Call `begin(&header)`, any number of
`write_chunk(bytes)` calls totalling exactly the declared size, and `end()` for each
entry. Call `finish()` or `into_inner()` explicitly to emit the two end markers.
No bytes are written automatically on drop. An I/O failure poisons the writer because
the sink may already contain a partial record. Callers are responsible for flushing
the underlying sink.

Use `tar::header(path, dir, size, mode, uid, gid, mtime)` for a new record with a
nonempty relative byte path. Components must be ordinary names. Paths longer than
100 bytes need a slash split into a prefix of at most 155 bytes and a name of at most
100 bytes. Directory size must be zero. Encoding rejects numbers too large for the
fixed octal fields. Passing an existing record to begin preserves its raw metadata.

## Proof boundary

| Area | Machine-checked against AnTT |
|---|---|
| [Fields](tar_fields/specs/Lib.antt) | Unsigned octal with ASCII space trimming and first-NUL termination, unsigned checksum replacing positions 148 through 155 with spaces, first NUL, all-zero check, padding less than 512 and aligned size plus padding |
| [Header](tar_header/specs/Lib.antt) | Record length, magic, supported type, checksum comparison, size and directory restriction, raw path assembly and optional metadata numbers |
| [Reader](tar_stream/specs/Lib.antt) | Exact per-call event and next state, consumed-byte bound, rollback on error or short read, body and padding conservation |
| [Builder](tar_build/specs/Lib.antt) | Validated header acceptance, exact chunk budget, refusal of overrun and unfinished entries, padding count, idempotent two-record finish |

The Rust blocking I/O adapters, header construction, sink writes and interoperability
are tested only. There is no proof of full archive round trips, global chunk invariance,
equivalence to tar-rs or resource use. The header inspector accepts a nonempty name
without validating it as a filesystem path. It does not require mode, uid, gid or mtime
to be present or readable. Treat missing numeric attributes as absent.

## Build and compare

Use x86-64 Linux with AVX2, Bazel 9.3.1, Rust 1.97 and a built sibling
[Rattle checkout](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56).
From the repository root run

```bash
bazel build //...
mkdir -p build
cargo run --locked --manifest-path tests/oracle/Cargo.toml > build/vectors
bazel-bin/tests/vector_test/vector_test build/vectors
```

Require exit status zero at each step. The locked upstream generator creates an empty
archive and 64 seven-entry archives in memory. The replay uses 11 chunk schedules for
each archive and compares header offsets, file offsets, decoded metadata, path and body
bytes. It rebuilds each canonical fixture and compares the entire result. The 715
comparisons include repeated fixtures across different delivery schedules. The extra
checks cover incomplete entries, rejected writes, archive truncation, malformed headers,
padding, end markers, unread body skipping and retaining bytes after the archive.

[Proof boundaries](SOUNDNESS.md) · [Security](SECURITY.md) · [Third-party material](THIRD_PARTY.md) · [GPL-3.0-only](LICENSE)
