<img src="docs/logo.svg" width="88" alt="Tar records flowing from a tape reel">

# tar-rattle

Incremental tar archive reading and writing over blocking Rust streams, with Rattle proofs for
header decoding, record alignment and byte accounting. A partial port of
[tar 0.4.47](https://crates.io/crates/tar/0.4.47) with a distinct API.

**Research preview.** The port and Rattle compiler are unaudited. Use controlled inputs.
There is no filesystem extraction, path safety guarantee or compression. The default reader
and writer support plain ustar files and directories. An optional profile adds ordinary
GNU headers, long names, links, positive binary numbers and selected local PAX fields.
Both require unsigned checksums, zero-filled padding and two terminal zero records.
No sparse files, devices, global PAX, legacy formats or PAX writing.

| Scope | Evidence |
|---|---|
| Proved | Header and numeric field decoding, numeric encoding, PAX record boundaries, alignment, reader transitions and writer byte budgets against AnTT models |
| Tested | Blocking I/O, whole-header assembly, metadata application, member iteration and comparisons with the pinned crate |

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

## Extended reading

Call `tar::Archive::with_extensions(reader, metadata_limit)` for the wider profile.
Read and skip bodies in the same way. The limit is per logical member, capped at
1,048,576 bytes. It counts the total body length of extension records, including
any final NULs. It excludes framing and padding. A zero limit still permits direct
GNU records, hard links and symlinks. Links and directories must have empty bodies.
A link target is returned by `link_name_bytes()` and is never followed.

- GNU path and link extensions must be nonempty, terminate in exactly one NUL
  and precede their logical member. A long path and a long target may appear together.
- A local PAX header may supply `path`, `linkpath`, `size`, `uid` and `gid`.
  These overrides apply once. A PAX size replaces a parseable header size before
  the body and padding budget is set. The effective size must be at most
  2^64 − 1,024 and the next aligned offset must fit in 64 bits. The size
  and IDs use unsigned decimal digits. IDs must be below 2^62. A link
  target requires a hard link or symlink member. Keys `mtime`, `atime`, `ctime`, `uname`,
  `gname` and `comment` remain available in `pax_bytes()` only.
- Each record has a decimal byte count, a space, a nonempty key, an equals
  sign, a nonempty value and a trailing LF. Reject internal LF and NUL, unknown
  or duplicate keys, multiple PAX headers, and mixtures of PAX and GNU extensions
  for one member. No more than 128 key-value records may be inspected.
- `attributes()` returns mode, effective uid and gid, and the original header's
  integral mtime. Nonessential malformed fields may be absent. `size()` gives the
  effective length. `header()` retains the on-wire record. `raw_header_position()`
  and `raw_file_position()` refer to the member after any extension records.

For a Rattle caller, use `tar_stream::Archive::admit` at the start of a nonzero
header, passing exactly 512 bytes. Supply the previously validated local size
override if any, and the remaining extension budget. Continue with `next` for
payloads, padding and terminal records. The caller must manage pending metadata
and reject dangling descriptors. The Rust adapter handles these steps.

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

For GNU output use `begin_gnu(path, kind, link, size, attrs)` in place of `begin`.
Pass a `tar::Attributes` value with mode, uid, gid and mtime. Use byte `b'0'` for
a regular file, `b'5'` for a directory, `b'1'` for a hard link and `b'2'` for a symlink.
Only links require a target. The same relative component checks apply to both names.
The writer automatically emits GNU extensions for names over 100 bytes, subject
to the combined 1 MiB extension limit. It checks the names and numeric fields
before writing any descriptor. Continue with `write_chunk` and `end` as above.

## Proof boundary

| Area | Machine-checked against AnTT |
|---|---|
| [Fields](tar_fields/specs/Lib.antt) | Unsigned octal with ASCII space trimming and first-NUL termination, unsigned checksum replacing positions 148 through 155 with spaces, first NUL, all-zero check, padding less than 512 and aligned size plus padding |
| [Header](tar_header/specs/Lib.antt) | Record length, magic, supported type, checksum comparison, size and directory restriction, raw path assembly and optional metadata numbers |
| [Reader](tar_stream/specs/Lib.antt) | Exact per-call event and next state, consumed-byte bound, rollback on error or short read, body and padding conservation |
| [Builder](tar_build/specs/Lib.antt) | Validated header acceptance, exact chunk budget, refusal of overrun and unfinished entries, padding count, idempotent two-record finish |
| [Numeric fields](tar_numbers/specs/Lib.antt) and [encoding](tar_encode/specs/Lib.antt) | Exact fixed-width octal and positive base-256 encodings and their supported decoding rules |
| [Extended headers](tar_extended/specs/Lib.antt) | Dialect, type, effective length, positive metadata size bounded by the supplied budget and 1 MiB, and GNU path and link fields |
| [PAX](tar_pax/specs/Lib.antt) | Checked decimal conversion and the exact key, separator and end offsets of a local record |

The Rust blocking I/O adapters, full header assembly, metadata handling and interoperability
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

Require exit status zero at each step. The [locked upstream generator](tests/oracle/src/main.rs)
creates 65 ustar, 32 GNU and 32 local PAX archives in memory. The [replay](tests/vector_test/src/main.rs)
compares the same 129 fixtures under 11 delivery schedules. These 1,419 comparisons
cover decoded headers, path and link bytes, positions, payloads and skipping unread
bodies. The ustar and GNU fixtures also undergo byte-for-byte reconstruction.
PAX is read only. Separate checks cover numeric boundaries, incomplete streams,
rejected writes, short reads, aggregate metadata limits and retaining trailing input.

[Proof boundaries](SOUNDNESS.md) · [Security](SECURITY.md) · [Third-party material](THIRD_PARTY.md) · [GPL-3.0-only](LICENSE)
