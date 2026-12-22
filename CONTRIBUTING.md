# Contributing

Preserve the event numbers, retained-suffix rule and explicit writer finalization.
When changing a checked computation, update its [model](SOUNDNESS.md) and contract
together. Keep ordinary Rust I/O assumptions explicit. Use only synthetic byte
fixtures and never extract files.

Run the [comparison](README.md#build-and-compare) on Linux. Include a failing
boundary case and the corrected result. For changes to alignment, test lengths 0,
1, 511, 512 and 513 with a following entry. Check a single deliberately changed
value against the unchanged contract in isolation. Inspect the actual open goal.

Keep generated fixtures, local configuration and credentials out of commits.
Follow [security guidance](SECURITY.md) for private reports.
