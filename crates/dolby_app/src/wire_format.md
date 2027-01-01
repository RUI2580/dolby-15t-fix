# Dolby App wire format — D′ object family v1 (4a: P1 / PL1)

This file is the single normative description for the Playing object family.
`AudioDumpNative` and `PlayingCodec` implement it; the other JNI codecs link here.

## Layers

1. **D′ wire** is a UTF-8 Java/Rust string (no JSON, no serde). Its separator is
   `FS = U+0002`; it never contains a trailing `FS`. Wire values are transported
   as-is. Golden fixtures store **raw wire plaintext**, never a hex wrapper.
2. **Golden TSV** is a test serialization only: hex is used for free-form inputs
   such as dumpsys text. The expected wire column and JNI arguments/results stay
   raw. `<null>` in the new fixture denotes a Java null / Rust `None`; the literal
   `-` is an actual wire result for `main`/`parseMain` meaning “no main track”.
3. **Nested Source (4b, reserved here)**: the existing Source D′ itself contains
   `FS`. When a Source is embedded inside a CodecClients/Extractors object it is
   lower-case UTF-8 hex encoded once, so its `FS` bytes cannot break the outer
   record. P1/PL1 have no nested or free-form string fields and therefore add no
   hex layer whatsoever.

## P1

`P1 FS f0 FS f1 ... FS f15` — exactly 17 tokens when split with `FS` and a
negative split limit. There is no null field. Fields follow `Playing` exactly:

| index | field | type |
|---|---|---|
| 0 | thread_type | i32 |
| 1 | thread_rate | i32 |
| 2 | hal_format | i32 |
| 3 | hal_mask | i64 |
| 4 | devices | i64 |
| 5 | pid | i32 |
| 6 | uid | i32 |
| 7 | session | i32 |
| 8 | id | i32 |
| 9 | port | i32 |
| 10 | format | i32 |
| 11 | mask | i64 |
| 12 | rate | i32 |
| 13 | usage | i32 |
| 14 | muted | bool |
| 15 | dap | bool |

## PL1

`PL1 FS n` followed, for each of the `n` records, by `FS f0 ... FS f15`.
Equivalently tokens are `[PL1, n, 16 fields, 16 fields, ...]`; the token count
must equal `2 + 16*n`. `n == 0` is valid and canonically `PL1 FS 0`.
Records are ordered; duplicate Playing records are preserved.

## Canonical tokens and failure contract

- Integers are signed base-10 ASCII. Canonical form is `0` or an optional `-`
  followed by a non-zero digit and digits; no `+`, leading zero, `-0`, spaces,
  Unicode digits or underscores. Values must fit the field's i32/i64 range.
- `n` is a non-negative canonical ASCII decimal (no sign/leading zero), bounded
  by Java `int` max `2147483647`; arithmetic checking token counts must not
  overflow. Encoders always emit the canonical form.
- Booleans are exactly lower-case `true` or `false`.
- `encode_playing` / `encode_playings` are total on their typed inputs.
  `decode_playing`, `decode_playings`, `parse_main` return `None` on any
  invalid input and never panic. Java `PlayingCodec.fromWire` /
  `listFromWire` return null for the same invalid inputs (and for null).
- `key(P1)` first decodes P1, then returns the original raw ASCII
  `pid/uid/session/id/port/format/mask/rate/threadType/devices` string. It is
  **not** hex wrapped. Invalid P1 returns null/`None`.
- `main(PL1)` selects by the original `AudioDump.main` scoring (strictly greater
  replaces, so ties keep the first). A valid PL1 with no eligible track returns
  the literal `-`; invalid PL1 returns null/`None`.
- `parseMain(dump)` is exactly `main(parse(dump))`; a valid non-null dump with no
  winner returns `-`. A null dump has no Rust `&str` counterpart and is reported
  as null at JNI. (The original Java `AudioDump.parse(null)` /
  `main(null)` dereference null and throw NPE; the JNI adapter deliberately maps
  null input to its failure return before entering Rust.)
- `playerExclusive(text, pid)` uses the original Java semantics: null text or
  non-positive pid is false; every nonblank line must be an all-digit token
  shorter than 10 UTF-16 units numerically equal to pid, with at least one line.

FS or NUL has no escape in P1/PL1 because every field is numeric/boolean; any
such byte makes the token invalid. JNI converts Java strings via the existing
modified-UTF-8 helpers, while wire separators remain ordinary Unicode chars.

## CC1 (CodecClients, 4b)

`CC1 FS n FS name0Hex FS ... FS name(n-1)Hex FS signatureHex FS foreign_vendor_ac4`.
Token count with a negative split limit is exactly `n + 4`
(`CC1`, `n`, `n` names, `signature`, `foreign_vendor_ac4`). `n` is a
non-negative canonical count bounded by i32::MAX; names keep their original
order and duplicates; name elements and `signature` are non-null strings
(empty string encodes as the empty token); `foreign_vendor_ac4` is canonical
i32. Strings are lower-case `hex(UTF-8)`; `-` is **not** a valid string token
here (only `Source.kind` uses `-` for null). Invalid input → `None`/null.

## EX1 (Extractors, 4b)

`EX1 FS system FS ownerCount` followed, for each owner in ascending signed
i32 order, by `FS owner FS m FS src0Hex FS ... FS src(m-1)Hex`.
Token count is exactly `3 + 2*ownerCount + sum(m_i)`: `EX1`, `system`,
`ownerCount`, then for each owner its `owner`, `m`, and `m` source tokens.
`system` and every `owner` are canonical i32; `ownerCount` and each `m` are
non-negative canonical counts bounded by i32::MAX; owners must be strictly
ascending (duplicate or out-of-order owners are rejected). Each `m` is
non-negative (an owner with an empty Source list is representable); every
`srcHex` is lower-case `hex(UTF-8(Source D′ plaintext))` and must decode via
`playback_format::decode_source` to a non-null `Source` (the `-` null sentinel
is forbidden inside a list). The Source D′ produced by
`playback_format::encode_source` itself contains `FS`, so this single hex
layer prevents separator collision; P1/PL1 have no nested string at all.
Invalid input → `None`/null.

## 4b JNI return conventions

- `codecClients(dump, pid)` / `extractors(dump)` return CC1 / EX1 plaintext;
  null dump returns Java null (failure sentinel, before entering Rust).
- `uniqueExtractor(extractorsWire, owner)` returns Source D′ plaintext for a
  unique track, or `-` for "no unique track" (matching Java `null` after
  `SourceCodec.decode`); an invalid EX1 wire returns Java null.
- `systemHasActive(extractorsWire)` returns a jboolean; an invalid EX1 wire
  returns `false`.
