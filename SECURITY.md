# Security

This unaudited research port handles restricted ustar, GNU and local PAX records. Use synthetic
or otherwise controlled inputs. Never treat a successful header check as authentication.
The tar checksum is additive and easy to recompute.

Do not use names as filesystem paths. Readers return raw name bytes and do not reject
absolute names, parent directories, duplicate labels or embedded separators. The header
encoder checks slash-separated components, but accepts backslashes and drive prefixes.
An octal field ends at its first NUL, even if other bytes follow. Mode, uid, gid and
mtime are optional inspection results. Malformed metadata can coexist with valid framing.

The extended reader enforces a per-member budget, up to 1 MiB, for the sum
of metadata bodies. These may be retained while the next member is read.
Returned names and retained PAX values can involve extra copies. Total memory
is not bounded by that budget alone. Reject metadata without a following
member. Do not interpret a hard link or symlink target as a trusted path.

The PAX size can replace the value in the physical record. Use `Entry::size`
for body accounting, `path_bytes` and `link_name_bytes` for effective labels,
and `attributes` for effective numeric owner IDs. The exposed header remains
unchanged. Other readers may handle duplicate keys, mixed extensions, binary
numerics and missing terminators differently. The extended mode rejects a
mixed GNU and PAX metadata chain. Never change profiles mid-archive.

Apply independent limits to input length, entry count, member size, retained bytes, CPU
time and output size. A large advertised entry can make a blocking reader wait or skip
for a long time. Bound each read and stop on an unexpected error. An entry body is
delivered before subsequent records and end markers have been checked. Reject unexpected
trailing bytes separately if a caller expects exactly one archive.

A writer can fail after a partial write. Discard the partial output. Completing an archive
requires an explicit finish or into_inner and a separate flush of any buffered sink.
No filesystem extraction or permission application is provided.

Report problems privately to the maintainer with synthetic input, expected behavior and
revision. Keep personal data and credentials out of reports.
