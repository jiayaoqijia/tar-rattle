---
name: tar-rattle
description: Use for incremental ustar and GNU archive iteration, payload streaming, skipping unread entries and checking 512-byte records in Rattle.
license: GPL-3.0-only
---

# tar-rattle

Start with [the API](../../README.md), [proof boundaries](../../SOUNDNESS.md)
and [security guidance](../../SECURITY.md). This unaudited research port accepts
strict ustar and an optional extended profile. It does not support extraction or decompression.

## Read

- For a blocking Rust stream, depend on `//tar` and call `Archive::new(reader)`.
  Read each borrowed entry with a fixed buffer. A subsequent `next_entry` skips
  an unread member. Handle errors through the final end marker.
- For a Rattle reader, depend on `//tar_stream`. Call `Archive::next(xs, eof)`.
  Keep the unread prefix on tag 0 and append more bytes. Tag 1 stops parsing.
  Consume the count in field 1 on every other event. Tag 2 gives a 512-byte
  header. Feed exactly those bytes to `//tar_header` for metadata.
- Process only tag 3 as body data. Tags 4 and 5 are padding and the first
  zero record. Require tag 6 for success. Check any remaining input separately.
  Treat all names as untrusted bytes and impose independent input and work limits.

## Work with extensions

- For ordinary GNU members, links and selected local PAX keys, use
  `Archive::with_extensions(reader, metadata_limit)`. The upper limit is
  1,048,576 bytes per logical entry. Charge both long-name terminators.
- Use `size()` and `path_bytes()` on the logical entry. The physical header
  can differ when a descriptor preceded it. Use `attributes()` for the
  effective uid and gid. Leave fractional PAX times as raw metadata.
- In Rattle, call `tar_stream::Archive::admit` for complete, nonzero
  headers at a member boundary. Supply the remaining metadata budget.
  Apply a validated local override once. `tar_pax::read` checks one row.
  The caller is responsible for pending descriptor policy.

## Write and check

- In Rust, use `tar::header` to encode supported fields. For each record call
  `Builder::begin`, `write_chunk` for exactly the declared size and `end`.
  Finish explicitly, recover the writer and flush it. Discard partial output on error.
- Use `begin_gnu` for a GNU member with explicit kind, optional target and
  `Attributes`. It emits any needed long descriptors. PAX writing is unsupported.
- In Rattle, `//tar_build` checks the budget. Emit the header and data only after
  acceptance. Emit the returned number of zero bytes for `end` and `finish`.
- Run the locked Linux comparison from the README. Require exit status zero from
  the full Bazel build. The Rust adapters and upstream agreement are tested only.
