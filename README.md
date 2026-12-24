# strata

[![CI](https://github.com/ethanstoner/strata/actions/workflows/ci.yml/badge.svg)](https://github.com/ethanstoner/strata/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**A DICOM viewer served by one small Rust program: point it at a folder of CT or
MRI files and browse the study in your browser, in 2D or GPU volume rendering,
with no PACS to stand up and no import step.**

![strata rendering a chest CT in 3D](docs/images/hero.png)

*A 60-slice chest CT from the public TCGA-LUAD collection, raymarched at full
resolution in the browser. Bone transfer function, 180 HU threshold.*

### Highlights

- Indexes a 1,026-slice, 517 MB CT study in **~100 ms** by reading DICOM
  headers only, never pixel data
- Cut cold volume assembly on that study from **5.1 s to 1.07 s** with
  parallel decode; an on-disk pyramid cache serves it in **0.09 s** after a restart
- A four-level volume pyramid lets a modest laptop load **1 MB instead of
  64 MB** of the same study; the 513 MB full-resolution volume is refused
  cleanly instead of crashing the GPU
- **161 automated tests** (90 Rust, 71 TypeScript) on generated malformed
  DICOM fixtures, plus 7 that run against real public studies

**Rust · axum · SQLite · rayon · dicom-rs · TypeScript · WebGL2 · Vite**

Built with AI assistance.

---

## Overview

There is a real gap between *having* DICOM files and *looking* at them.

| | what it costs you |
| --- | --- |
| OHIF, the mature open-source viewer | built around Orthanc or another DICOMweb server that every study is ingested into first; it can open local files, but you load them into the browser again each session |
| 3D Slicer, Horos, other desktop viewers | a full desktop application to install and learn on every machine |
| Python and matplotlib | slice thumbnails, not a viewer: no windowing, no 3D, no scrolling |

Researchers, students, and ML engineers working with public imaging datasets
mostly end up doing the matplotlib thing, because standing up a PACS to glance
at one study is absurd. strata is for them. It reads the files where they
already are and serves a viewer at `localhost`:

- **Slice view:** scroll the stack, drag to window the Hounsfield range, five
  radiology presets (lung, bone, brain, soft tissue, mediastinum)
- **Volume view:** GPU raymarching with an editable transfer function,
  gradient lighting, MIP mode, and a pyramid level selector

<p align="center">
  <img src="docs/images/lung-slice38.png" width="49%" alt="Lung window">
  <img src="docs/images/volume-1026slice.png" width="49%" alt="1026-slice volume">
</p>

*Left: lung window, showing pulmonary vasculature against air-filled lung.
Right: a 1,026-slice abdominal study volume-rendered from the pyramid.*

## Architecture

```
DICOM directory
      │
      ▼
strata-dicom ──── headers only, no pixel decode
      │           group by SeriesInstanceUID, order by geometric depth
      ▼
strata-server ─── SQLite index, axum HTTP API, parallel decode,
      │           pyramid construction, bounded on-disk cache
      ▼
strata-web ────── slice view: int16 texture → isampler2D → shader windowing
                  volume view: R16F 3D texture → raymarcher → transfer function
```

The two render paths deliberately differ. Slices use an integer texture so
Hounsfield values stay exact; the volume uses `R16F` because integer textures
are not filterable in WebGL2, and raymarching without trilinear filtering
aliases badly.

| Endpoint | |
| --- | --- |
| `GET /api/health` | status, series count, cache usage |
| `GET /api/series` | all series with dimensions and quality flags |
| `GET /api/series/:uid` | detail including per-slice depths and scan warnings |
| `GET /api/series/:uid/slices/:n` | one slice, raw little-endian `int16` |
| `GET /api/series/:uid/volume?level=N` | a pyramid level, raw little-endian `int16` |

## Engineering Highlights

The interesting problems in medical imaging are not rendering. They are the
ways a program can be confidently, silently wrong.

- **Ordered slices by patient-space geometry, never `InstanceNumber`.** The
  slice normal is the cross product of the row and column direction cosines,
  and the sort key is each slice's position projected onto it.
  `InstanceNumber` is unreliable in real data, and sorting by it produces a
  volume that renders perfectly and shows anatomy that does not exist. A
  series whose slices face different directions (a swept-in localizer, a
  multi-group MR acquisition) has no stacking axis, so it is flagged with a
  warning and the volume view refuses it. The same goes for two contrast
  phases stored at the same positions. Missing slices and gantry tilt get a
  warning.
- **Rejected non-finite values at the parse boundary.** `ImagePositionPatient`
  is a decimal *string*, and `"nan"` parses to a valid `f64`. A NaN sort key
  misplaces exactly one slice while every other slice sorts correctly. An
  early `slice_normal` guard of `magnitude < 1e-9` failed open on NaN, because
  `NaN < x` is `false` in IEEE-754.
- **Decoded pixels by the stored bits, not the word size.** A 12-bit signed
  sample in a 16-bit word has its sign at bit 11, and older files keep overlay
  graphics in the spare bits above it. `dicom-pixeldata` returns the raw word
  when no lookup table is applied, which turns -1000 HU into 3096, so strata
  masks and sign-extends it.
- **Never fabricated Hounsfield calibration.** `dicom-pixeldata`'s rescale
  accessor silently substitutes an identity slope and intercept when the tags
  are missing. strata reads tag presence directly, so an uncalibrated series
  reaches the UI as `hu_calibrated: false` instead of being presented as HU.
  So does an MR or PET series, whose rescale is into other units.
- **Parallelised slice decode: 5.1 s to 1.07 s** for a cold 64 MB pyramid
  level of the 1,026-slice study. Slices decode across cores with rayon, each
  into the chunk of the volume its position owns, because slice order is the
  one invariant that must not be disturbed. A test checks the parallel output
  is byte-identical to a sequential decode.
- **Measured before cascading the pyramid.** Building level 2 from level 1
  instead of from level 0 does about 8x less work; on the 1,026-slice study
  the two differ by at most 1 HU (mean 0.09 HU over 4.2M voxels), so every
  level cascades.
- **Stopped the cache outgrowing the data.** Level 0 of the large study is
  513 MB and can never be served, yet an earlier version cached it, making the
  cache bigger than the 517 MB source. Unservable levels now stay in memory
  only; all three servable levels together take 73 MB on disk, under an LRU
  byte budget.
- **Kept per-file failures local.** A corrupt file becomes a warning naming
  the file, not a failed scan, so one bad file does not cost the rest of the
  archive. A header that lies about its size is refused before any memory is
  reserved for it.
- **Closed the browser route to local patient data.** Listening on localhost
  does not stop a web page that points its own domain at 127.0.0.1 (DNS
  rebinding). strata refuses any request whose `Host` is not this machine.

### Measured performance

Numbers from `scripts/bench.ps1` (indexing, slice fetch) and `curl` timings
against the release server (volume, cold start), each repeated across runs.
AMD Ryzen 9 9950X3D (16C/32T), 93.6 GB RAM, Windows 11 Pro. Sizes in MiB.

| | 60-slice chest CT | 1,026-slice abdominal CT |
| --- | --- | --- |
| Index (parse + group + order, warm OS cache) | ~5.5 ms | **~100 ms** |
| Index rate | ~11,000 slices/sec | **~10,400 slices/sec** |
| Process start to serving | | 0.57 s |
| Slice fetch p50 | 6.5 ms | |
| Level 1 volume (256×256×513, 64 MB), cold (not yet assembled) | | **1.07 s** |
| Level 1 volume, warm in memory | | 0.05 s |
| Level 1 volume, warm from disk after restart | | **0.09 s** |
| Disk cache after levels 1-3 | | 73 MB |

zstd was measured and rejected for the disk cache. It shrinks the level 1
payload from 64 MB to 29-36 MB, but decompression alone costs 24-53 ms against
a warm-from-disk path of about 90 ms. That latency is not worth it for a cache
that is already bounded.

## Getting Started

Requires a recent stable Rust (tested with 1.100) and Node 20+. Run the server
from the repository root: it serves the UI from `web/dist`.

```bash
git clone https://github.com/ethanstoner/strata && cd strata
cargo build --release
cd web && npm install && npm run build && cd ..

./scripts/fetch-sample.sh          # real CT study, ~17 MB download, no account needed
cargo run --release -p strata-server -- --data-dir data/sample
```

Open <http://127.0.0.1:8080>. On Windows use `.\scripts\fetch-sample.ps1`.
The fetcher pulls a public clinical study from the National Cancer Institute's
TCIA archive; `--size large` gets a ~500-slice study that exercises the pyramid.

## Testing

```bash
cargo test --workspace       # 90 pass; 7 more need real data (below)
cd web && npm test           # 71 pass
```

DICOM fixtures are valid files generated at test time rather than committed
binaries, so each test declares exactly the malformation it needs: shuffled
instance numbers, absent tags, missing preamble, non-finite positions, mixed
slice orientations, two series interleaved in one directory, a file cut off at
every possible byte.

Tests needing real imaging data are marked `#[ignore]`. Six run against the
default sample; `level2_cascade_error_vs_direct_from_level0` needs the
1,026-slice study (CPTAC-CCRCC) in `data/big`:

```bash
./scripts/fetch-sample.sh
./scripts/fetch-sample.sh --out-dir data/big --collection CPTAC-CCRCC \
  --series-uid 1.3.6.1.4.1.14519.5.2.1.6450.2626.154966562989640574627543147474
cargo test --workspace -- --ignored --nocapture
```

## Known limits and scope

- **Full resolution is not servable for large studies.** Level 0 of the
  1,026-slice study is 513 MB, past both the response guard and practical GPU
  3D texture limits. The pyramid is mandatory, not an optimisation.
- **Not every DICOM file opens.** Uncompressed, deflated, RLE and lossless JPEG
  files were checked against pydicom on a real slice and match exactly. JPEG
  2000, JPEG-LS and colour images are not supported and show an error. Of a
  multi-frame file only the first frame is shown, and enhanced CT/MR files,
  which keep their geometry per frame, are skipped with a warning.
- **Pixels travel as `int16`.** Rescaled values are rounded to whole numbers,
  and anything outside -32768 to 32767 is clipped. That covers CT, but not
  every PET or 16-bit MR file.
- **The window stored in the file is not used.** CT opens in the soft-tissue
  window, anything else in the full range of its first slice.
- **No left/right or head/foot labels**, and gantry tilt is reported but not
  corrected in 3D.
- **The scanner table renders as anatomy.** Its ribbed core is dense enough to
  pass a bone threshold. That is faithful rendering of real data; clinical
  workstations remove the table, and strata does not.
- **No annotation, segmentation, or measurement tools. No DIMSE / C-STORE
  networking.** It reads files from disk only.
- **Single user, no authentication.** Intended to run on your own machine.
- **For research and education.** Not a medical device, not FDA cleared, not
  validated for diagnosis, and not HIPAA audited. Do not use it to make
  clinical decisions.

## What I Learned

- **Measure the measuring tool.** The first slice benchmark read over 250 ms
  per request. Almost all of it was PowerShell's `Invoke-WebRequest`, which
  opens a new connection and parses every body; `curl` with keep-alive
  measures the same endpoint at about 6.5 ms. The harness now uses a
  kept-alive `HttpClient`, and every number in this README comes from a
  script or a repeatable `curl` run.
- **The dangerous bugs here don't crash.** A wrong slice order, a NaN that
  slips past a `<` guard, and a library quietly defaulting a missing rescale
  all produce images that look right. So did the first 3D camera, which drew a
  mirror image: the patient's left and right were swapped, and only a test
  object shaped like the letter F made it visible. The fix each time was to make the
  invariant explicit at the boundary and write a fixture that breaks it,
  including one where orientation had been parsed for every slice and never
  checked.
- **Caching can cost more than it saves.** Persisting every pyramid level
  made the cache larger than the study it was caching, and compressing it
  would have traded 64 MB of disk for up to 60% more latency. Both were
  caught by measuring, not by reasoning about it.

## License

MIT
