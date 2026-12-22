# What the proofs cover

The eight `#![total]` Rattle libraries use AnTT list and natural-number models.
The contracts relate each successful build's source code to those models. They
rely on Rattle's type checker, proof checker, standard library contracts,
compiler and x86-64 Linux execution assumptions. The models specify this port.
There is no formal derivation from the POSIX standard or the upstream Rust crate.

## Record fields

[tar_fields](tar_fields/specs/Lib.antt) sums an entire 512-byte record.
It substitutes 32 for every byte from offset 148 through 155. The loop
invariant tracks bytes remaining and bounds the running sum by 255 times
the number of processed bytes. The returned sum is at most 130,560.

The octal reader accepts digits 0 through 7, optional outer ASCII spaces
and an optional NUL terminator. It stops at the first NUL and requires at
least one digit. The accumulator stays below 2^36. That allows all twelve
octal digits in an unterminated size field. The strict encoder reserves one
byte for a NUL and accepts only sizes below 2^33.

For every size, including the largest usize, the returned padding is below
512 and size plus padding is divisible by 512 in the mathematical model.
The implementation computes from the remainder and never needs to add
padding to the size in machine arithmetic.

## Entry boundaries

[tar_header](tar_header/specs/Lib.antt) requires a complete record with exact
ustar magic and version, a nonempty name, type 0, 48 or 53, a matching unsigned
checksum and an octal body size. A directory must have size zero. The path and
attribute inspectors can be called independently. They inspect a complete
record without checking the checksum or other fields. Call `read` to validate
the header. A path has at most 155 prefix bytes, a slash and 100 name bytes.

[tar_stream](tar_stream/specs/Lib.antt) models the reader as a marker phase,
remaining body length and remaining padding length. The event contract gives
the exact next decision and bounds consumption by the supplied length.
Need-input and error events leave the state unchanged. A header event sets
the size and aligned padding budget. Body events subtract precisely their
consumed count from the body budget. Padding events do the same for the
padding budget. Zero checks apply only to padding and to complete records at
header boundaries. An all-zero payload remains ordinary body data.

[tar_build](tar_build/specs/Lib.antt) keeps a phase and the pending byte
counts. Beginning a member requires a validated header. Accepted writes
deduct the input length exactly. Finishing the member requires a zero body
budget. The returned count tells the sink how many zeros to emit. Finishing
the archive returns 1,024 once and zero on subsequent calls.

## Extended profile

[tar_numbers](tar_numbers/specs/Lib.antt) accepts 8-byte and 12-byte numeric
fields. An initial byte below 128 selects the octal reader. Binary fields are
big-endian. In an 8-byte field the top bit marks a binary value, the next bit
must be clear, and the remaining bits give an unsigned value below 2^62. In a
12-byte field the first four bytes must be `80 00 00 00` in hexadecimal.
The last eight bytes give an unsigned 64-bit value. Other binary encodings,
including negative ones, are unsupported.

[tar_encode](tar_encode/specs/Lib.antt) specifies every output byte by its
place value. The 8-byte encoder switches at 2^21 and the 12-byte encoder
at 2^33. A value beyond the octal range is rejected unless binary mode is
enabled. Mode and checksum fields use the narrow encoder with binary mode
disabled. The exact encoding and decoding contracts are separate. Their
composition has comparison tests, with no general round-trip theorem.

[tar_extended](tar_extended/specs/Lib.antt) recognizes both header signatures.
GNU uses `ustar`, two spaces and a NUL. Unlike ustar the GNU name never uses
a prefix. A local PAX descriptor may have an empty name, as in tar-rs output.
Regular files accept a validated size override, with an effective size at most
2^64 − 1,024. This leaves room for adding one header and rounding a body to
the next record. Directory and link sizes must be zero after overrides.
Metadata descriptors have positive body sizes bounded by the supplied budget
and 1 MiB. They cannot be given a local size override. The long-name reader
requires exactly one final NUL.

[tar_pax](tar_pax/specs/Lib.antt) specifies decimal parsing as a digit fold
with a checked maximum of 2^64 − 1. The record reader returns the start of
the key, the equals sign offset and the first unread position. Its bounds
ensure the key and value are both nonempty. Each record must fit the remaining
input and end with LF. Reading an entire map and interpreting the keys are
the Rust adapter's responsibility.

The extended reader transition accepts a physical header only at a member
boundary. It checks both remaining counts and the marker phase before
installing the new body and padding lengths. The extended builder accepts
one physical header at a time and rejects PAX descriptors. Both profiles
use the same checked body, padding and finalization rules.

## Tested boundary

The [Rust adapters](tar/src/lib.rs) and [comparison harness](tests/vector_test/src/main.rs)
are ordinary Rust. The separate [locked generator](tests/oracle/src/main.rs)
constructs and reads in-memory fixtures through tar 0.4.47. The harness compares
the same archive in different chunk sizes. It reconstructs the canonical ustar and
GNU fixtures. Local PAX is read only. Complete header assembly, I/O, applying
extensions and keeping the cumulative position are tested in Rust.
It also tests malformed and incomplete records, dropping unread entries and
handling sink failures. Tests cannot establish equivalence for arbitrary
archives, source behavior, chunk schedules or output devices. The library
provides no extraction, authentication, filesystem policy or resource guarantee.

## Negative controls

The [seven source substitutions](evidence/controls.tsv) were built individually
against unchanged contracts. Six left open return goals. Replacing spaces
with zero in the checksum left its running-sum invariant unproved. The restored
full build and comparison succeeded. This checks whether these specific
changes are detected. It cannot establish that every mistake will be caught.

The [eight extended-profile substitutions](evidence/extended-controls.tsv)
each left an open return goal. Five came from independent review. They cover
the decimal limit, a local size override, a binary sign bit, a leading octal
digit and PAX refusal during GNU writing. The remaining three change the PAX
separator, exact metadata cap and padding gate. Restoring all sources gave
a successful build of all 20 targets and 1,419 passing comparisons.
