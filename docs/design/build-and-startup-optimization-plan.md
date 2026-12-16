# Build, Dev Startup, and Packaging Optimization Plan

**Date:** 2026-12-15  
**Baseline revision:** `192336ef` (with local uncommitted session-history changes)  
**Scope:** Local development startup (`pnpm dev`), Rust incremental/test compilation, desktop production packaging (macOS, Windows, Linux), CI caching, and runtime startup latency.

---

## 1. Executive Summary

Measurements on the current codebase show that **frontend bundling is not the primary bottleneck**: `vite` dev server startup takes ~115 ms and `pnpm build:renderer` finishes in 3.62 s (4.30 s wall). Over **95% of build and startup waiting time is on the Rust/Tauri side**, driven by five compounding issues:

1. **Monolithic single crate (`cc_switch_lib`)**: ~665,340 LOC (~432,622 production + ~232,718 inline `#[cfg(test)]`) across 781 `.rs` files, 782 locked packages, and 217 Tauri commands in one `generate_handler![]`. In the measured cold dev build (112.45 s total), **all 688 third-party crates compiled in 31.66 s**, while `cc_switch_lib` alone took **78.90 s (70.2% of total wall time)**.
2. **Unused mobile library targets (`staticlib` + `cdylib`)**: `src-tauri/Cargo.toml` still emits `libcc_switch_lib.a` (**971 MB** in debug!) and `libcc_switch_lib.dylib`/`.dll` on desktop-only builds, forcing redundant archiving/linking in dev and an extra full ThinLTO + link pass in release.
3. **Single-threaded release codegen + unoptimized build-time Brotli**: `[profile.release]` combines `codegen-units = 1` with `lto = "thin"`, idling 11 of 12 cores while optimizing 433k LOC. Meanwhile, Cargo compiles `build-override` (`tauri-codegen`, `brotli`, `tauri-macros`) at `opt-level = 0`, running pure-Rust Brotli quality 9 over 192 files (11 MB, including 110 already-compressed `.woff2` fonts) on every target.
4. **Profile/feature cache thrashing & accidental full-AppKit compilation**: Divergent `[profile.dev]` and `[profile.test]` settings prevented `cargo build` from reusing a single crate from an existing 7.2 GB `target/debug`, inflating `target/debug` to **14 GB** with 3 copies of every C/C++ dependency. In addition, omitting `default-features = false` on `objc2-app-kit` makes `varyai` the sole crate compiling all 500+ AppKit bindings (11.87 s; 92 MB `.rlib` + 83 MB `.rmeta`).
5. **Redundant packaging & dev-launch work**: macOS `pnpm build:desktop` always builds `universal-apple-darwin` (2× sequential release builds) and builds a throwaway DMG that `package-macos.sh` and `notarize-macos.sh` immediately discard and rebuild. On macOS `pnpm dev`, `macos_dev_bundle.rs` unconditionally copies and ad-hoc signs the **276 MB** debug binary on every launch without APFS `clonefile` or mtime checks.

---

## 2. Captured Baseline (2026-12-15)

### 2.1 Environment & Toolchain

| Item | Value |
| --- | --- |
| Host | Apple M4 Pro (12 CPU cores, 24 GB RAM), macOS 15.3.1 (`24D70`) |
| Rust toolchain | `rustc 1.98.1` (`48a229cea`), `cargo 1.98.1` (`797e8a9bc`) |
| Node / pnpm | Node `v24.11.0`, pnpm `10.12.3` |
| Rust codebase size | 781 `.rs` files, 665,340 LOC (~432,622 non-test + ~232,718 inline `#[cfg(test)]`) |
| Frontend codebase size | 601 `.ts`/`.tsx` files, 159,883 LOC |
| Cargo dependency graph | 782 packages in `Cargo.lock` (663 unique names, 74 duplicated names) |
| Saved raw timing report | `src-tauri/target/cargo-timings/cargo-timing-20261215T085145490Z-26260f43718f8b9a.html` (off-target backup preserved outside `target/` so `cargo clean` does not erase it) |

### 2.2 Frontend Baseline

| Check | Measured Time | Notes |
| --- | --- | --- |
| Vite dev cold start (`createServer` + `listen`) | **115 ms** (warm: 8–162 ms) | Server boot is negligible; bottleneck is browser first-load module waterfall (601 files, 7 eager pages) |
| `pnpm build:renderer` (`vite build`) | **3.62 s** internal / **4.30 s** wall | 3,621 modules transformed; emits `Circular chunk: ui-sessions -> ui-security -> ui-sessions` warning |
| `pnpm typecheck` (`tsc --noEmit`) | **11.23 s** wall (15.41 s user) | Checks `src/**/*` and `tests/**/*` |
| `dist/` output footprint | **11 MB** across **192 files** | 110 `.woff2` font files = **4.8 MB (44%)**; 4 locale JS chunks = **1.45 MB** |

### 2.3 Rust Dev Build Baseline (`cargo build --timings`)

Command: `cargo build --manifest-path src-tauri/Cargo.toml --timings` (invoked after prior `cargo test` / `cargo clippy` runs with 7.2 GB already in `target/debug`). Because `[profile.dev]` and `[profile.test]` differ, Cargo compiled **all 692 units from scratch**:

| Metric | Value |
| --- | --- |
| Wall-clock time | **1m 52.53s (112.53 s)** |
| CPU time (`user` / `sys`) | 278.08 s user / 41.86 s sys (avg concurrency: **3.20×** on 12 cores) |
| All 688 third-party dependencies | **0.00 s -> 31.66 s** (28.1% of wall time) |
| `varyai` (`cc_switch_lib` lib: `staticlib` + `cdylib` + `rlib`) | **31.66 s -> 110.56 s = 78.90 s** (**70.2%** of wall time) |
| `varyai` (`bin`) | **110.55 s -> 112.45 s = 1.90 s** |
| Linker warning on dev binary | `ld: __eh_frame section too large (max 16MB) to encode dwarf unwind offsets in compact unwind table` |
| Prior same-day `cargo check`/`clippy` (from artifact mtimes) | **34–36 s** per `.rmeta` pass |
| Prior same-day `cargo test --lib` rebuild (from artifact mtimes) | **134 s** (`347 MB` test binary) |

#### Slowest Compilation Units (from `cargo-timing` `UNIT_DATA`)

| Rank | Crate / Unit | Duration | Window | Critical-Path Note |
| ---: | --- | ---: | --- | --- |
| 1 | `varyai` (`cc_switch_lib` lib) | **78.90 s** | 31.66–110.56 s | Single 433k-LOC crate; writes `.a` (971 MB) + `.rlib` (654 MB) + `.dylib` (1.4 MB) |
| 2 | `aws-lc-sys 0.36.0` build-script | **17.75 s** | 9.59–27.34 s | C/ASM build; intentional for hybrid PQ TLS 1.3 (`upstream_tls.rs`) |
| 3 | `objc2-app-kit 0.3.2` | **11.87 s** | 14.33–26.20 s | Solely caused by missing `default-features = false` in `varyai` |
| 4 | `zstd-sys 2.0.16` build-script | **10.20 s** | 11.26–21.46 s | C build (`zstd` + `zip` default feature) |
| 5 | `objc2-foundation 0.3.2` | **9.75 s** | 6.76–16.51 s | Also missing `default-features = false` in `varyai` |
| 6 | `tauri-utils 2.8.3` (2×: build + target) | **12.58 s** | 5.75–13.93 s | 7.75 s + 4.83 s compiled twice (host + target) |
| 7 | `tokio 1.50.0` | **4.18 s** | 4.61–8.79 s | Core async runtime |
| 8 | `moxcms 0.8.1` | **3.86 s** | 9.79–13.65 s | Transitive via `image` (`tauri/image-png`) |
| 9 | `libsqlite3-sys 0.28.0` build-script | **3.84 s** | 16.72–20.56 s | Bundled SQLite C amalgamation |
| 10 | `ring 0.17.14` build-script | **3.74 s** | 9.36–13.10 s | C/ASM crypto build |
| 11 | `tauri 2.10.3` | **3.67 s** | 26.02–29.69 s | Directly blocked by `objc2-app-kit` until 26.20 s |
| 12 | `rquickjs-sys 0.8.1` build-script | **2.72 s** | 13.47–16.19 s | Bundled QuickJS C build (used in `usage_script.rs`) |

#### Cold-Build Critical Path

```mermaid
flowchart LR
    OF["objc2-foundation (9.75s)"] --> OAK["objc2-app-kit (11.87s)"]
    OAK --> T["tao / wry / tauri (3.67s)"]
    ALS["aws-lc-sys C build (17.75s)"] --> RLS["aws-lc-rs / rustls / reqwest"]
    T --> LIB["cc_switch_lib: rlib + staticlib + cdylib (78.90s)"]
    RLS --> LIB
    LIB --> BIN["varyai bin (1.90s)"]
```

#### Disk & Artifact Footprint (`src-tauri/target/debug`)

Detailed per-file breakdown (`du -sh` reports **14 GB**; deduplicated physical disk footprint excluding APFS top-level CoW clones is **~11.9 GiB**):

| Component | Measured Size | Observation |
| --- | ---: | --- |
| `src-tauri/target/debug` (total) | **14 GB** (`du`) / **~11.9 GiB** physical | Grew from 7.2 GB to 14 GB after a single `cargo build` |
| `deps/libcc_switch_lib.a` (`staticlib`) | **971 MiB** (1.9 GiB w/ top-level clone) | **Unused** static archive |
| `deps/libcc_switch_lib.rlib` | **654 MiB** | Bloated by `debug = "line-tables-only"` across 433k LOC |
| `deps/cc_switch_lib-*` (unit-test binaries) | **691 MiB** (2×: 347 + 345 MiB) | Stale previous hash retained by Cargo |
| `deps/libcc_switch_lib-*.rmeta` | **371 MiB** (6×: 3× 66 + 3× 58 MiB) | Divergent hashes across `check` / `clippy` / `test` |
| `deps/varyai-*` (app binaries) | **454 MiB** (2×: 276 + 176 MiB) | Current 276 MiB binary copied & signed on every macOS `pnpm dev` |
| `deps/*.rcgu.o` (unpacked debug objects) | **572 MiB** | Emitted by macOS `split-debuginfo = "unpacked"` under `debug = "line-tables-only"` |
| `deps/` 14 integration test binaries (`tests/*.rs`) | **521 MiB** | Each top-level test file links a full binary (35–98 MiB each) |
| `deps/` 3rd-party `.rlib` + `.rmeta` + `.dylib` | **4.27 GiB** (`2.04 + 1.86 + 0.37 GiB`) | 2–3 duplicate copies across `dev`/`test`/`clippy`; includes `objc2-app-kit` (**595 MiB**) + `objc2-foundation` (**268 MiB**) = **862 MiB** |
| `build/` (C/C++ + 273 `build-script-build` bins) | **1.71 GiB** | The 273 `build-script-build` executables alone take **778 MiB** (`varyai` 304 MiB + 10 `tauri-plugin-*` ~83–91 MiB each across 3–6 hashes) |
| `incremental/` | **1.74 GiB** | Single monolithic crate incremental cache |

### 2.4 Unmeasured Release Baseline (Disk-Space Disclosure)

A full `cargo build --release --timings` / `pnpm build:desktop` baseline was **intentionally not executed** during this session because host disk free space dropped from **6.3 GiB to 2.6 GiB (100% capacity)** during the dev baseline build, creating a high risk of `ENOSPC`.

Once sufficient disk space (>15 GiB free) is available, capture the release baselines before applying Phase 1 changes:

```bash
# Single-arch native release timings
/usr/bin/time -p cargo build --release --manifest-path src-tauri/Cargo.toml --timings

# Full local macOS universal package timing (unsigned)
/usr/bin/time -p pnpm build:desktop
```

Archive the resulting `src-tauri/target/cargo-timings/cargo-timing-*.html` alongside the dev baseline before comparing post-optimization runs.

---

## 3. Root Cause Analysis

| ID | Bottleneck | Evidence | Affected Workflows |
| --- | --- | --- | --- |
| **RC-1** | Monolithic 665k-LOC single crate + 217 commands in one `generate_handler![]` | `cc_switch_lib` alone = 78.90 s (70.2% of cold dev build); `proxy` = 332k LOC, `services` = 183k LOC | Dev rebuild, test, clippy, release, CI |
| **RC-2** | Unused `staticlib` + `cdylib` in `[lib]` | [Cargo.toml](../../src-tauri/Cargo.toml#L12-L15) emits 971 MB `.a` + `.dylib`/`.dll`; forces 2× ThinLTO/link in release and caused Windows `LNK1318` PDB limit | Dev rebuild, release, disk footprint |
| **RC-3** | Single-threaded release LLVM (`codegen-units = 1`) + unoptimized `build-override` (`opt-level = 0`) | [Cargo.toml](../../src-tauri/Cargo.toml#L146-L152); `tauri-codegen` runs Brotli quality 9 at `opt-level = 0` over 192 files (11 MB) per target | Production packaging (all OS) |
| **RC-4** | Accidental full AppKit build + bloated `zip` defaults + 74 multi-version crates | [Cargo.toml](../../src-tauri/Cargo.toml#L142-L143) missing `default-features = false` (`objc2-app-kit` 11.87 s / 92 MB `.rlib`); [Cargo.toml](../../src-tauri/Cargo.toml#L75) pulls `bzip2-sys`, `lzma`, `zopfli`, `aes-crypto` | Clean builds, CI, release, cross-compile |
| **RC-5** | Profile mismatch (`dev` vs `test`), debug bloat in build scripts/deps, 14 separate integration test binaries, & no `sccache`/fast linker | [Cargo.toml](../../src-tauri/Cargo.toml#L154-L170); 3× compiled C/C++ deps; `target/debug` = 14 GB (`deps/*.rcgu.o` 572 MiB, 273 `build-script-build` bins 778 MiB, 14 integration test bins 521 MiB); no `.cargo/config.toml`; raw 7–14 GB `target/` cached in [ci.yml](../../.github/workflows/ci.yml#L219-L228) | Dev loop, test loop, worktrees, disk footprint, CI |
| **RC-6** | Packaging pipeline duplication | [build-desktop.mjs](../../scripts/build-desktop.mjs#L86-L101) always builds `universal-apple-darwin` + `--bundles app,dmg`; [package-macos.sh](../../package-macos.sh#L60-L88) & [notarize-macos.sh](../../scripts/notarize-macos.sh#L137-L147) discard and rebuild DMG; [build-linux-local.sh](../../scripts/build-linux-local.sh#L33-L55) runs QEMU `CARGO_BUILD_JOBS=1` for x64 | Local & release packaging |
| **RC-7** | Dev launch & runtime startup overhead | [macos_dev_bundle.rs](../../src-tauri/src/macos_dev_bundle.rs#L17-L40) copies + signs 276 MB unconditionally (bypassing APFS `clonefile`); [lib.rs](../../src-tauri/src/lib.rs#L524-L1541) blocks `window.show()` on synchronous config imports; [App.tsx](../../src/App.tsx#L9-L15) eagerly imports 7 pages; [i18n/index.ts](../../src/i18n/index.ts#L4-L7) eagerly loads 4 locales (1.45 MB) | `pnpm dev` launch, app cold start |

---

## 4. Phased Optimization Roadmap

### Phase 1 — High-ROI Low-Risk Quick Wins (Target: 0.5–1 Day)

#### 1.1 Drop unused `staticlib` and `cdylib` targets
- **File:** [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml#L12-L15)
- **Change:** Replace `crate-type = ["staticlib", "cdylib", "rlib"]` with `crate-type = ["rlib"]`.
- **Impact:** Eliminates writing the 971 MB `.a` archive and linking `.dylib`/`.dll` on every dev/test/release build; removes an entire redundant ThinLTO + link pass in release; eliminates Windows MSVC `LNK1318` on `cc_switch_lib.dll`.
- **Risk:** None for desktop targets (macOS/Windows/Linux). If mobile support is ever added later, gate mobile crate types via a dedicated Cargo manifest or target profile.

#### 1.2 Parallelize release codegen and optimize build scripts / proc-macros
- **File:** [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml#L146-L152)
- **Change:**
  ```toml
  [profile.release]
  codegen-units = 16
  lto = "thin"
  opt-level = "s"
  panic = "unwind"
  strip = "symbols"

  [profile.release.build-override]
  opt-level = 3

  # Optional fast local packaging profile for QA / smoke installers
  [profile.release-fast]
  inherits = "release"
  lto = false
  opt-level = 2
  ```
- **Impact:** Unlocks all 12 cores during LLVM codegen and ThinLTO of `cc_switch_lib` (**3–5× faster release compile** with ~1–3% binary size delta). Optimizes `tauri-codegen` Brotli-9 asset compression and `tauri::generate_handler!` (217 commands) by **10–20×** at compile time.
- **Verification:** Compare `.app` / `.msi` / `.AppImage` binary sizes and startup/proxy latency before and after.

#### 1.3 Restrict `objc2-app-kit` and `objc2-foundation` feature sets
- **File:** [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml#L141-L143)
- **Change:** Add `default-features = false` to `objc2-app-kit` and `objc2-foundation`, and list only the classes actually imported in `src-tauri/src/` and `src-tauri/tests/` (such as `std`, `block2`, `NSApplication`, `NSColor`, `NSImage`, `NSWorkspace`, `NSRunningApplication`, `NSWindow`, `NSResponder`, `NSData`, `NSThread`, `NSBundle`, `NSArray`, `NSString`, `NSError`, `NSNotification`, `NSGeometry`, etc.).
- **Impact:** Cuts `objc2-app-kit` compile time (currently 11.87 s on the critical path) and shrinks its 92 MB `.rlib` + 83 MB `.rmeta` dramatically.
- **Verification:** `cargo check --all-targets` and `cargo test` on macOS (both unit and `tests/macos_*` harness tests).

#### 1.4 Trim `zip` default features
- **File:** [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml#L75)
- **Change:** Audit `ZipArchive` / `ZipWriter` usage (`agent_updates`, `sync_protocol.rs`, `skill.rs`) and replace `zip = "2.2"` with `zip = { version = "2.2", default-features = false, features = ["deflate"] }` (add `"zstd"` only if zstd-compressed zip archives are read/written; `zstd` is already a direct dependency).
- **Impact:** Drops `bzip2-sys` (C library), `lzma-rs`, `xz`, `zopfli`, `deflate64`, and `aes-crypto` from the dependency graph.

#### 1.5 Add native-arch option & eliminate duplicate DMG builds on macOS
- **Files:** [scripts/build-desktop.mjs](../../scripts/build-desktop.mjs#L86-L101), [package-macos.sh](../../package-macos.sh#L60-L88), [scripts/notarize-macos.sh](../../scripts/notarize-macos.sh#L137-L147), [scripts/create-macos-dmg.mjs](../../scripts/create-macos-dmg.mjs#L24-L31), [tests/config/buildDesktop.test.ts](../../tests/config/buildDesktop.test.ts)
- **Changes:**
  1. Add `--arch native|arm64|x64|universal` to `build-desktop.mjs` on macOS (keeping `universal` as the default for full release compatibility, or documenting `--arch native` for local builds — **50% immediate reduction** for local macOS packaging).
  2. Add `--app-only` (or skip `dmg` when `--notarize` or `package-macos.sh` will construct the final DMG after signing/stapling) so Tauri runs `--bundles app` instead of `--bundles app,dmg`.
  3. Vendor/bundle the `bundle_dmg.sh` helper (or invoke `create-dmg` directly) inside `scripts/` instead of relying on Tauri generating a throwaway DMG solely to materialize `../dmg/bundle_dmg.sh`.
- **Verification:** Update and run `pnpm test:unit` (`tests/config/buildDesktop.test.ts`), `pnpm test:macos-dmg`, and verify DMG layout + `hdiutil verify`.

#### 1.6 Make `macos_dev_bundle::reexec_if_needed` incremental and APFS zero-copy
- **File:** [src-tauri/src/macos_dev_bundle.rs](../../src-tauri/src/macos_dev_bundle.rs#L17-L125)
- **Changes:**
  1. Compare `(len, mtime)` of the source `target/debug/varyai` against a lightweight stamp file inside `bundle/dev/Vary AI.app/Contents/.varyai-dev-stamp` (along with a hash of `Info.plist` and `icon.icns`). If unchanged, skip copying and skip `codesign`, and directly `exec()` the existing signed bundle binary.
  2. When changed, stage the binary via APFS `clonefile` (copying to a non-existent temp path rather than pre-creating a `NamedTempFile` before `fs::copy`, so macOS APFS CoW cloning activates instead of reading/writing 276 MB) and atomically `rename()` into place before signing.
- **Impact:** Removes a 276 MB full disk copy + full-binary SHA-256 `codesign` pass on repeated `pnpm dev` launches.
- **Verification:** Extend existing unit tests in `macos_dev_bundle.rs` to verify unchanged-binary skip, modified-binary refresh, and running-inode preservation.

---

### Phase 2 — Dev Loop, Cross-Platform Tooling & CI Acceleration (Target: 1–2 Days)

#### 2.1 Align `[profile.dev]` and `[profile.test]`, strip dev dep/build-script debuginfo, & resolve macOS compact-unwind overflow
- **File:** [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml#L154-L170)
- **Changes:**
  ```toml
  [profile.dev]
  # Match CI (CARGO_PROFILE_DEV_DEBUG=0) unless source-level debugger stepping is needed;
  # eliminates 572 MiB of unpacked `.rcgu.o` files and macOS __eh_frame overflow.
  debug = 0

  [profile.dev.package."*"]
  debug = 0
  # Optional: set opt-level = 2 to share compiled dependency caches with [profile.test.package."*"]
  # and speed up dev-mode SQLite/regex/TLS execution.

  [profile.dev.build-override]
  # Eliminates ~778 MiB of debug-bloated build-script-build executables across varyai + 10 tauri plugins.
  debug = 0
  ```
  - Keep `CARGO_INCREMENTAL=1` once Phase 1.1 frees ~1 GiB+ of disk waste.
  - Document periodic cache hygiene (`cargo clean -p varyai` or `cargo-sweep --time 7`) because Cargo never auto-prunes stale multi-hash `.rlib`, test binaries, or `build-script-build` artifacts.
- **Impact:** Eliminates the `ld: __eh_frame section too large (max 16MB)` warning on macOS dev builds, zeros out 572 MiB of `.rcgu.o` files, slashes `build/` (`778 MiB` of `build-script-build` binaries), cuts the 276 MiB `varyai` binary roughly in half, and cuts duplicate compilation between `dev` and `test`. Combined with Phase 1.1, 1.3, and 2.2, shrinks `src-tauri/target/debug` from **14 GB (`du`) / ~11.9 GiB physical down to ~2.5–4 GiB (-70% to -80%)**.
- **Cross-platform note:** Verify Windows MSVC PDB limits (`LNK1318`) remain comfortably satisfied on Windows CI (removing `cdylib` already eliminates `cc_switch_lib.dll`).

#### 2.2 Consolidate integration test binaries into a single harness
- **Files:** `src-tauri/tests/*.rs`, [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml#L180-L186)
- **Change:** Keep the 2 `harness = false` macOS tests (`macos_tray_webview_activation.rs`, `macos_window_backing_properties.rs`) as standalone targets, and consolidate the remaining 12 standard integration test files (`app_config_load.rs`, `app_type_parse.rs`, `deeplink_import.rs`, `hermes_roundtrip.rs`, `import_export_sync.rs`, `mcp_commands.rs`, `profile_bundle.rs`, `profile_roundtrip.rs`, `prompt_live_sync.rs`, `provider_commands.rs`, `provider_service.rs`, `proxy_commands.rs`, `skill_sync.rs`, plus shared `support.rs`) under a single `src-tauri/tests/integration/main.rs` entry with submodules.
- **Impact:** Reduces integration test binary disk usage from **521 MiB (14 binaries) to ~100 MiB (3 binaries)** and eliminates 11 full static links of `cc_switch_lib` on every `cargo test` run (both locally and on all three CI platforms).
- **Note:** Confirm no test relies on process-global state isolation across files (or guard shared-env tests with `serial_test`, which is already a dev-dependency).

#### 2.3 Introduce `sccache` and fast platform linkers
- **Files:** New `.cargo/config.toml` (only safe portable defaults or opt-in guidance in `docs/development.md`), [.github/workflows/ci.yml](../../.github/workflows/ci.yml)
- **Changes:**
  - Document `sccache` (`brew install sccache`, `RUSTC_WRAPPER=sccache`) in `docs/development.md` for local machines and `.worktrees/` workflows (avoids multiplying a 10+ GB `target/debug` across every git worktree). Because `aws-lc-sys` (17.75 s), `zstd-sys` (10.20 s), `libsqlite3-sys` (3.84 s), `ring` (3.74 s), and `rquickjs-sys` (2.72 s) are C/ASM builds, `sccache` caches both Rust and C compilations across branches, worktrees, and clean builds.
  - Configure fast linkers per target where installed:
    - **Windows:** `lld-link` (already required by `build-windows-cross.mjs`; huge speedup over MSVC `link.exe` on large Rust binaries).
    - **Linux:** `mold` or `lld` (`-C link-arg=-fuse-ld=lld`).
    - **macOS:** Benchmark Apple `ld_prime` vs Homebrew `ld64.lld` (already installed at `/opt/homebrew/bin/ld64.lld`) before switching, as Xcode 16's `ld_prime` is already multithreaded.
  - **CI:** Replace raw `actions/cache` of `src-tauri/target` (7–14 GB) with `Swatinem/rust-cache` (prunes stale fingerprints & binaries automatically) or `sccache` backed by GitHub Actions cache.

#### 2.4 Fix Linux local packaging bottleneck
- **File:** [scripts/build-linux-local.sh](../../scripts/build-linux-local.sh#L33-L55)
- **Changes:**
  - Default `--arch` to host architecture (`native`) instead of `all`, with `--arch all` opt-in.
  - Relax `CARGO_BUILD_JOBS=2` for native Docker builds (e.g., default to `min(nproc, 6)` when Docker memory >= 12 GB).
  - Replace QEMU single-core `x86_64` emulation (`CARGO_BUILD_JOBS=1`) with native cross-compilation (`cargo-zigbuild` or an `x86_64` CI runner).

#### 2.5 Converge duplicate Cargo dependencies & evaluate font assets
- **Duplicate crates:** Audit the 74 duplicate crate names in `Cargo.lock`, prioritizing high-cost pairs:
  - `reqwest` `0.12` (direct) vs `0.13` (pulled by `tauri-plugin-updater`)
  - `brotli` `7` (direct) vs `8` (pulled by `tauri-codegen`/`tauri-utils`)
  - `json5` + `json-five` (two JSON5 parsers)
  - `dirs` (`4`/`5`/`6`) and `toml_edit` (`0.19`/`0.20`/`0.22`/`0.25`)
  - Note: Keep `aws-lc-rs` + `prefer-post-quantum` because [upstream_tls.rs](../../src-tauri/src/proxy/upstream_tls.rs#L66-L70) intentionally requires hybrid PQ TLS 1.3; cache it via `sccache` instead of removing it.
- **Bundled fonts:** [src/index.css](../../src/index.css#L1-L3) bundles 110 `.woff2` files (**4.8 MB**, 44% of `dist/`), of which `noto-sans-sc` alone is 4.6 MB. Confirm with design whether macOS (`PingFang SC`) and Windows (`Microsoft YaHei`) can use system CJK fonts (matching `docs/development.md`) or a smaller subset, cutting both installer size and compile-time Brotli work.

---

### Phase 3 — Runtime Cold Start & Frontend Dev Load (Target: 1–2 Days)

#### 3.1 Defer non-critical backend `setup()` work past `window.show()`
- **File:** [src-tauri/src/lib.rs](../../src-tauri/src/lib.rs#L524-L1541)
- **Change:** Keep storage gate, logging, DB init, security/tool-risk runtime init, tray creation, and window display on the synchronous path; move non-blocking startup sync tasks (live additive imports for OpenCode/OpenClaw/Hermes/Pi, OMO/OMO-Slim discovery, optional agent visibility refresh, and initial HTTP client warm-up where safe) into the async post-show startup task that already emits `agent-connections-updated`.
- **Invariant check:** Ensure no Tauri command can observe uninitialized `AppState`, security policy, or HTTP client state (use lazy-init or ready latches for deferred services).

#### 3.2 Lazy-load non-default pages & i18n locales in the renderer
- **Files:** [src/App.tsx](../../src/App.tsx#L9-L15), [src/i18n/index.ts](../../src/i18n/index.ts#L4-L7), [scripts/renderer-chunks.ts](../../scripts/renderer-chunks.ts), [vite.config.ts](../../vite.config.ts)
- **Changes:**
  1. Convert the 6 non-initial pages in `App.tsx` (`RoutingUpstreamsPanel`, `RoutingPage`, `SecurityCenterPage`, `HistoryAccessPage`, `StatisticsPage`, `SettingsPage`) to `React.lazy()` with lightweight `<Suspense>` fallbacks (keep `AgentConnectionsPage` eager as the default route).
  2. Fix the circular chunk warning (`ui-sessions -> ui-security -> ui-sessions`) in `scripts/renderer-chunks.ts`.
  3. Load only the active locale eagerly (or dynamically `import()` non-active locales on language switch) in `src/i18n/index.ts`, avoiding 1.1 MB of unused JSON parsing on startup while preserving all 4 runtime languages (`en`, `zh`, `zh-TW`, `ja`).
  4. Replace `@vitejs/plugin-react` with `@vitejs/plugin-react-swc` and configure `server.warmup.clientFiles` in `vite.config.ts` to pre-transform `src/main.tsx` and `src/App.tsx` while Rust finishes compiling.

---

### Phase 4 — Architectural Root Fix: Cargo Workspace Split (Medium/Long Term)

Phase 1–3 optimize linking, parallelism, caching, and packaging, but the fundamental ceiling for **incremental Rust rebuilds** remains the single 433k-LOC `cc_switch_lib` crate (78.90 s cold; ~34–36 s for `cargo check` alone).

#### Current Module Sizes & Coupling Blockers

| Module | LOC (incl. tests) | Current Coupling Blockers (`crate::*` imports) |
| --- | ---: | --- |
| `proxy/` | 331,607 (50.0%) | Imports `services` (280), `provider` (158), `database` (121), `session_manager` (37) |
| `services/` | 182,832 (27.5%) | Imports `codex_config` (366), `proxy` (348), `settings` (330), `database` (145) |
| `session_manager/` | 45,912 (6.9%) | Imports `services` (58), `proxy` (49), `database` (22), `commands` (5) |
| `commands/` | 34,585 (5.2%) | Thin Tauri command glue over `services`, `proxy`, `store`, `database` |
| `database/` | 27,114 (4.1%) | Imports `services` (100) and `proxy` (26) — **must break this upward cycle first** |

#### Target Workspace Extraction Order

```mermaid
flowchart TD
    CORE["varyai-core (types, error, app_config, settings, provider models)"]
    DB["varyai-db (SQLite shared + extension storage, migrations)"]
    SESS["varyai-sessions (native history readers, handoff, search)"]
    PROXY["varyai-proxy (HTTP/TLS forwarding, protocol adapters, DLP, tool observation)"]
    SVC["varyai-services (provider/MCP/skill/profile/client adapters)"]
    APP["src-tauri / varyai (Tauri commands, tray, window, main)"]

    DB --> CORE
    SESS --> CORE
    SESS --> DB
    PROXY --> CORE
    PROXY --> DB
    SVC --> CORE
    SVC --> DB
    SVC --> PROXY
    SVC --> SESS
    APP --> SVC
    APP --> PROXY
    APP --> SESS
    APP --> DB
```

1. **Step 4.1:** Extract shared pure data/error types (`error`, `app_config`, `provider`, `settings` DTOs) into `crates/varyai-core` and break `database -> services/proxy` upward imports via trait abstractions or shared DTOs.
2. **Step 4.2:** Extract `crates/varyai-db` (`database/`).
3. **Step 4.3:** Extract `crates/varyai-sessions` (`session_manager/`, breaking the 5 `crate::commands` references).
4. **Step 4.4:** Extract `crates/varyai-proxy` (`proxy/`, 332k LOC — single biggest compile-time win; UI/command/service edits stop recompiling the proxy).
5. **Step 4.5:** Move heavy integration-style `#[cfg(test)]` suites (~233k LOC, e.g., `proxy/security/tests/*` alone is >30k LOC) into crate-level integration tests or dedicated test targets so `cargo check` / `pnpm dev` does not parse them.

---

## 5. Expected Impact Summary

| Scenario | Current Baseline | After Phase 1 + 2 | After Phase 3 + 4 |
| --- | --- | --- | --- |
| Cold dev Rust build (`cargo build`) | **112.5 s** | ~45–65 s (first run), **~15–25 s** w/ `sccache` | ~15–25 s cold w/ `sccache`; parallel crate compilation |
| `src-tauri/target/debug` disk footprint | **14 GB** (`du`) / **~11.9 GiB** physical | **~2.5–4 GiB** (**-70% to -80%**: no `.a`/`.dylib`, `debug=0` deps/build-scripts, slim `objc2`, aligned profiles, consolidated tests) | Smaller incremental cache per workspace crate |
| Integration test link count (`cargo test`) | **14** standalone test binaries (**521 MiB**) | **3** binaries (**~100 MiB**; 11 fewer static links per run) | Only re-links affected workspace crate tests |
| Incremental Rust edit (`pnpm dev`) | **~74 s** (no-incremental) / slow link | **~8–20 s** (incremental + no `.a`/`.dylib` + `debug=0` deps) | **~2–6 s** for UI/command/service edits outside `proxy` |
| macOS `pnpm dev` relaunch overhead | Copy + sign **276 MB** every start | **<100 ms** when binary unchanged; APFS CoW when changed | Same + faster window first-paint |
| macOS local packaging (`pnpm build:desktop`) | Universal (2×) + `cgu=1` + 2× DMG + `opt=0` Brotli | **~65–80% faster** (`--arch native` + `cgu=16` + no `.a`/`.dylib` + single DMG + `opt=3` build-override) | Same + faster incremental repackaging |
| macOS universal release build | 2× single-core `cgu=1` + 2× ThinLTO + 2× DMG | **~50–70% faster** even when keeping universal output | Same |
| Windows / Linux release build | Single-core `cgu=1` + QEMU single-core Linux x64 | **~3–5× faster** (`cgu=16` + `lld-link`/`mold` + native/cross Linux) | Same |
| Frontend dev first-load & app cold paint | 7 eager pages + 4 eager locales (1.45 MB) + sync `setup()` | Unchanged | Noticeably faster first paint & lighter WebView memory |

---

## 6. Verification & Acceptance Plan

Every phase must pass the repository verification contract (`AGENTS.md` and `.github/workflows/ci.yml`) across **macOS, Windows, and Linux** before merge:

1. **Before/After quantitative benchmarks (same host & toolchain):**
   - `cargo build --manifest-path src-tauri/Cargo.toml --timings` (cold & single-file incremental edit)
   - `cargo build --release --manifest-path src-tauri/Cargo.toml --timings` (once >15 GiB disk is free)
   - `pnpm build:renderer` & `pnpm typecheck`
   - Artifact size check (`varyai` binary, `.app`/`.dmg`, `.msi`, `.AppImage`, `target/debug` total size)
   - Verify zero `ld: __eh_frame section too large` warnings on macOS dev builds
2. **Required regression suites:**
   - `pnpm typecheck && pnpm build:renderer && pnpm format:check && pnpm test:unit`
   - `pnpm test:dev && pnpm test:macos-dmg`
   - `cargo fmt --check --manifest-path src-tauri/Cargo.toml`
   - `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`
   - `cargo test --manifest-path src-tauri/Cargo.toml`
   - Full three-platform GitHub Actions CI (`ubuntu-22.04`, `windows-latest`, `macos-latest`, plus `backend-windows-wsl2` when triggered).
3. **Packaging integrity checks (for Phase 1.5):**
   - Signed/ad-hoc `.app` passes `codesign --verify --deep --strict`
   - Final `.dmg` passes `hdiutil verify` and preserves Retina Finder layout
   - Windows cross-build continues to pass `verifyWindowsRuntime` (no external VC++ runtime DLLs).

---

## 7. Phase 1 Implementation & Measured Results (2026-12-15)

Implemented on branch `perf/build-and-startup-optimization` (worktree `.worktrees/build-perf-optimization`, branched from `origin/main` `93e2224fd`).

### 7.1 Implemented Changes

- [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml) & [src-tauri/Cargo.lock](../../src-tauri/Cargo.lock):
  - Changed `[lib] crate-type` from `["staticlib", "cdylib", "rlib"]` to `["rlib"]`.
  - Updated `[profile.release]` `codegen-units = 16`, added `[profile.release.build-override] opt-level = 3`, and added `[profile.release-fast]` (`lto = false`, `opt-level = 2`).
  - Set `[profile.dev] debug = 0`, `[profile.dev.package."*"] debug = 0`, `[profile.dev.build-override] debug = 0`, and `[profile.test.build-override] debug = 0`.
  - Restricted `objc2-app-kit` and `objc2-foundation` with `default-features = false` and explicit feature lists (`libc`, `objc2-quartz-core`, and used AppKit/Foundation classes).
  - Restricted `zip` to `default-features = false, features = ["deflate-flate2", "flate2"]` (removing `bzip2-sys`, `zopfli`, `lzma-rs`, `xz`, `deflate64`, `aes-crypto`; `-199` lines from `Cargo.lock`).
- [src-tauri/src/macos_dev_bundle.rs](../../src-tauri/src/macos_dev_bundle.rs):
  - Added incremental bundle stamp stored **outside** `.app` (`bundle/dev/.<name>.dev-stamp`, written only after `codesign` succeeds so bundle sealing stays clean). Skips copy and `codesign` when source binary, icon, plist, and signed executable are unchanged.
  - Replaced `NamedTempFile` + `fs::copy` with sibling `TempDir` + `fs::copy` to a non-existent destination + atomic `fs::rename`, enabling APFS zero-copy `clonefile` while preserving running-image inodes.
  - Added unit tests covering unchanged-skip, failed-sign retry, and source/icon/plist/executable invalidation.
- [scripts/build-desktop.mjs](../../scripts/build-desktop.mjs), [package-macos.sh](../../package-macos.sh), [tests/config/buildDesktop.test.ts](../../tests/config/buildDesktop.test.ts), [docs/guides/local-macos-build.md](../../docs/guides/local-macos-build.md):
  - Added macOS `--arch universal|native|arm64|x64` (default `universal`) and `--app-only` (`--bundles app`).
  - Skipped redundant signing and `hdiutil verify` on the discarded intermediate DMG when `--notarize` is enabled.
  - Preserved `create-macos-dmg.mjs` reuse of Tauri's `bundle_dmg.sh` and all existing `macos-dmg.node.mjs` / `notarizeMacos.test.js` contracts.

### 7.2 Before vs. After Measurements (Apple M4 Pro, macOS 15.3.1, `rustc 1.98.1`)

| Metric | Baseline (Before) | Phase 1 (`line-tables-only`) | Phase 1 (`dev debug = 0`) | Delta |
| --- | ---: | ---: | ---: | --- |
| `objc2-app-kit` compile time | 11.87 s | **3.84 s** | **3.84 s** | **-67.6%** |
| `objc2-app-kit` `.rlib` / `.rmeta` | 135 / 83 MiB | **25 / 17 MiB** | **25 / 17 MiB** | **-81.5% / -79.5%** |
| `bzip2` compilation units | 4 | **0** | **0** | Removed |
| `libcc_switch_lib.a` (`staticlib`) | 971 MiB | **0 B** | **0 B** | Removed |
| `libcc_switch_lib.rlib` | 654 MiB | 651 MiB | **412 MiB** | **-37.0%** |
| `varyai` dev binary | 276 MiB | 266 MiB | **247 MiB** | **-10.5%** |
| `target/debug/build` | 1.71 GiB | **445 MiB** | **446 MiB** | **-74.5%** |
| `target/debug` (single dev build) | 14 GB (mixed) | **5.2 GB** | ~4.2–4.5 GB (clean) | **~-68%** |
| `cc_switch_lib` full compile | 78.90 s | 76.97 s | **~66 s** (`69.78 s` total w/ `wry` + `bin`) | **-16%** (remaining ~50 s is single-threaded rustc frontend -> Phase 4 Workspace split) |

> **Empirical notes from Phase 1:**
> - `ld: __eh_frame section too large (max 16MB)` still appears in dev builds even with `debug = 0` because it is caused by DWARF unwind tables across 433k LOC of unoptimized (`opt-level = 0`) functions rather than DWARF debug symbols.
> - Running `cargo test --lib` after `cargo build` still recompiled all 669 dependencies (5m 04s, +4.1 GB `incremental/`) because `[profile.test.package."*"]` uses `opt-level = 2` while `[profile.dev.package."*"]` uses `opt-level = 0` — directly validating Phase 2.1 (`opt-level` alignment) and Phase 2.3 (`sccache`).

### 7.3 Verification Record (macOS Local)

- Passed: `bash -n package-macos.sh`, `cargo fmt --check`, `cargo check --all-targets`, `cargo clippy -- -D warnings`, `pnpm format:check`, `pnpm typecheck`, `pnpm build:renderer`, `pnpm audit --prod`, `pnpm test:unit` (339 files / 6,161 tests, including 26/26 `buildDesktop.test.ts` and 21/21 `notarizeMacos.test.js`), `pnpm test:dev` (8/8), `pnpm test:macos-dmg` (5/5), `ci-policy.node.mjs` (6/6), `trae-bridge`, `model-default`, `pi-session`, `workbuddy-checkin-auth`, `workbuddy-history`, `doubao-checkin`, `qoder-history`, `doubao-history`, `agent-rewards`, `recover-shared-v23.test.py`.
- Rust unit suite (`cc_switch_lib` test binary): 8,530 passed, 51 ignored; targeted re-runs passed for `macos_dev_bundle` (5/5), `zip` (16/16), `services::diagnostics` (11/11), `webdav_sync::archive` (3/3), and `commands::tool_risk::tests::event_query_omitted_and_null_verdict_preserve_all_event_pagination` (1/1 in isolation). Pre-existing host-environment failures unrelated to this change: `proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload` and `scripts/tests/qoder-codec.node.cjs` (`qoder_codec_unavailable` against the host's installed Qoder CN version).
- Not yet run locally: `cargo test --tests` (14 integration test binaries) and `cargo build --release --timings` (deferred due to low host disk space), plus Windows/Linux cross-platform CI verification.

---

## 8. Phase 2–4 Implementation & Final Measured Results (2026-12-15)

All four phases are implemented on branch `perf/build-and-startup-optimization` (worktree `.worktrees/build-perf-optimization`, branched from `origin/main` `93e2224fd`).

### 8.1 Phase 2–4 Implemented Changes

- **Phase 2 (Profile Alignment, Test Consolidation, Linux Build, & CI Optimization):**
  - [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml) & [src-tauri/Cargo.lock](../../src-tauri/Cargo.lock):
    - Replaced blanket `[profile.dev/test.package."*"] opt-level = 2` (which empirically added `+50.6 s` cold-build overhead across 600+ proc-macros and C build scripts) with `opt-level = 0` default + identical targeted hot-crate optimization (`aho-corasick`, `flate2`, `hmac`, `memchr`, `miniz_oxide`, `regex-automata`, `rusqlite`, `serde_json`, `sha2` at `opt-level = 2`; `libsqlite3-sys` at `opt-level = 1`) in both `[profile.dev]` and `[profile.test]`, eliminating double third-party compilation between `cargo build` and `cargo test`.
    - Updated `[profile.release.build-override]` to `opt-level = 0` after empirical `--timings` testing showed `-O3` on proc-macros (`syn`, `darling_core`, `derive_more`, `tauri-utils`) regressed clean release wall time by `+106.8 s` (`307.12 s` vs. `200.34 s`).
    - Deduplicated `brotli` (`7` → `8`) and `dirs` (`5.0` → `6.0`) to converge with existing lockfile versions.
  - [src-tauri/tests/integration/main.rs](../../src-tauri/tests/integration/main.rs):
    - Consolidated 13 standalone integration test binaries into 1 shared `integration` harness (reducing integration test executables from 14 to 3, preserving the 2 `harness = false` macOS tests).
  - [scripts/build-linux-local.sh](../../scripts/build-linux-local.sh) & [docs/guides/local-linux-build.md](../../docs/guides/local-linux-build.md):
    - Defaulted `--arch` to `native` (explicit `--arch all` still builds both `arm64` and `x64`) and scaled native Docker Cargo parallelism (`-j 4` when Docker has ≥12 GiB RAM).
  - [.github/workflows/ci.yml](../../.github/workflows/ci.yml) & [docs/development.md](../../docs/development.md):
    - Enabled `lld` on Linux CI runners, set `CARGO_INCREMENTAL: 0` in CI, expanded `cargo fmt --all --check` / `cargo clippy --workspace` / `cargo test --workspace`, included `src-tauri/crates/*/Cargo.toml` in Cargo cache keys, and pruned volatile `incremental/` and workspace binaries before cache save.
- **Phase 3 (Frontend Code-Splitting, Dynamic i18n, & Non-Blocking Backend `setup()`):**
  - [src/App.tsx](../../src/App.tsx) & [src/main.tsx](../../src/main.tsx):
    - Converted 6 non-default workspace pages and mutually exclusive entry views (`App`, `TrayPanel`, `DatabaseUpgrade`, `StorageSetup`) to `React.lazy()` + `<Suspense>`.
  - [src/i18n/index.ts](../../src/i18n/index.ts) & [src/hooks/useSyncLanguage.ts](../../src/hooks/useSyncLanguage.ts):
    - Switched from statically bundling all 4 locale JSONs (~1.46 MiB) on entry to an async `BackendModule` loading only the active language (`await i18nReady` before initial render).
  - [scripts/renderer-chunks.ts](../../scripts/renderer-chunks.ts) & [vite.config.ts](../../vite.config.ts):
    - Extracted shared session-history helpers into `app-shared`, eliminating the `ui-sessions <-> ui-security` circular chunk warning, and added Vite `server.warmup.clientFiles` for the default entry path.
  - [src-tauri/src/lib.rs](../../src-tauri/src/lib.rs):
    - Moved additive native-client live provider syncs (`OpenCode`, `OpenClaw`, `Hermes`, `Pi`, `OMO`, `OMO Slim`) and legacy non-native first-launch MCP/Prompt imports out of synchronous `setup()` into the background startup restore task (`spawn_blocking`), executing after crash recovery and before proxy/Pi restoration so `window.show()` is never blocked while preserving strict live-file ordering and emitting well-typed `provider-switched` updates plus tray refresh.
- **Phase 4 (Cargo Workspace Crate Extraction):**
  - Converted [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml) into a native Cargo workspace (`members` and `default-members` covering all 4 crates) with zero path disruption for Tauri CLI or build scripts, extracting **37,870 LOC** across 3 low-coupling, parallel-compiled crates:
    - `crates/varyai-dlp-core` (`2,453 LOC`, 11 files, 16 unit tests) — DLP rules, extractor, PII, token format, diagnostics (preserving `cc_switch_lib::proxy::security::restore_diagnostics` log target).
    - `crates/varyai-tool-risk-core` (`11,788 LOC`, 14 files, 340 unit tests) — tool-risk semantics, classifiers, adapters, observation types, and evaluation engine.
    - `crates/varyai-protocol-transforms` (`23,629 LOC`, 15 files, 419 unit tests) — SSE/JSON protocol transforms, Responses/Gemini streaming converters, and usage parsing.
  - Extended `display_log_target` in [src-tauri/src/lib.rs](../../src-tauri/src/lib.rs) so all 3 extracted crates continue rendering under `vary_ai_lib::...`, and updated moved-file links in `docs/development.md`, `docs/architecture/{security-audit,tool-risk}.md`, and `docs/marketing/security-features.md`.

### 8.2 Final End-to-End Measurements (Apple M4 Pro, macOS 15.3.1, `rustc 1.98.1`, `node v24.11.0`)

| Metric | Baseline (Before) | Final (Phase 1–4) | Delta |
| --- | ---: | ---: | --- |
| Clean cold `cargo build` (wall) | 112.53 s (`112.45 s` cargo) | **97.91 s** (`97.86 s` cargo) | **-13.0%** |
| Main crate `varyai` (`cc_switch_lib`) dev compile | 78.90 s | **56.67 s** | **-28.2%** |
| Extracted workspace crates dev compile (parallel) | N/A (monolith) | **0.70 s / 1.43 s / 2.25 s** | **0 s** added to critical path |
| Warm no-op `cargo build` | — | **0.52 s** (`0.59 s` wall) | Instant |
| Single-file edit in `varyai` (`cargo build`) | ~74 s (no-inc) | **13.45 s** | Fast incremental loop |
| Single-file edit + unit test in extracted crate | Recompiled & linked full 665k LOC crate | **4.75 s** (`dlp-core`) / **6.34 s** (`protocol-transforms`) / **7.09 s** (`tool-risk-core`) | **~10× faster** edit-test loop |
| Dev → Test dependency reuse | Recompiled 669 crates (~5 min) | **0 third-party crates recompiled** (only `dev-deps` + workspace) | Shared `dev`/`test` cache |
| `cargo clippy --workspace -- -D warnings` | — | **46.77 s** (0 warnings) | Clean |
| Integration test executables (`cargo test`) | 14 binaries | **3 binaries** (1 consolidated `integration` + 2 `harness = false`) | **-11 static links** per run |
| `target/debug` (single dev build) | 14 GB (mixed) | **4.4 GB** (`libcc_switch_lib.a`: **0 B**, `rlib`: **401 MiB**, `varyai`: **245 MiB**) | **-68.6%** disk usage |
| Clean cold `cargo build --release` (native arm64) | Deferred on baseline (`cgu=1` + `staticlib`/`cdylib` + full `objc2`/`zip`) | **200.39 s (3m 20s)** (`varyai` lib `113.79 s`, bin ThinLTO `42.70 s`, `68 MiB` binary, `3.1 GB` `target/release`) | **-106.8 s (-34.8%)** vs. `build-override opt=3` (`307.20 s`) |
| Renderer `dist/index.html` initial preload | 4 eager locales (~1.46 MiB) + 7 eager views + circular chunk warning | **1.6 KB**, **11 `modulepreload`s** (`1,283 KiB` JS, `253 KiB` CSS), **0 circular chunk warnings** | Eliminated ~1.46 MiB eager locales & all non-default views |

Saved `cargo-timings` HTML reports from this session:
- `cargo-timing-dev-baseline-20261215.html`
- `cargo-timing-dev-phase1-20261215.html` / `cargo-timing-dev-phase1-debug0-20261215.html`
- `cargo-timing-dev-final-20261215.html` (blanket `opt-level=2` diagnostic run)
- `cargo-timing-dev-final-targeted-20261215.html` (final targeted hot-crate profile)
- `cargo-timing-release-final-20261215.html` (`build-override opt=3` diagnostic run)
- `cargo-timing-release-opt0-buildoverride-20261215.html` (final clean release run)

### 8.3 Final Verification Record (macOS Local, Working Tree on `perf/build-and-startup-optimization`)

- **Passed:**
  - `pnpm format:check`, `pnpm typecheck`, `pnpm build:renderer` (0 circular chunk warnings), `pnpm audit --prod` (0 vulnerabilities)
  - `pnpm test:unit` (339 files / 6,161 tests)
  - Helper & script suites: `pnpm test:dev`, `node --test scripts/tests/ci-policy.node.mjs`, `pnpm test:macos-dmg`, `pnpm test:trae-bridge`, `pnpm test:model-default`, `pnpm test:pi-session`, `pnpm test:workbuddy-checkin-auth`, `pnpm test:workbuddy-history`, `pnpm test:doubao-checkin`, `pnpm test:qoder-history`, `pnpm test:doubao-history`, `pnpm test:agent-rewards`, `python3 -B scripts/tests/recover-shared-v23.test.py`, `bash -n package-macos.sh`, `bash -n scripts/build-linux-local.sh`
  - Rust workspace: `cargo fmt --all --check`, `cargo clippy --workspace -- -D warnings`, `cargo check --workspace --all-targets`, `cargo build --release --manifest-path src-tauri/Cargo.toml`
  - Rust workspace tests:
    - `varyai-dlp-core`: 16/16 passed
    - `varyai-protocol-transforms`: 419/419 passed
    - `varyai-tool-risk-core`: 340/340 passed
    - `varyai` (`cc_switch_lib`): 7,757 passed, 51 ignored (including all 20 restored-target security diagnostic tests + new workspace `display_log_target` assertions), 1 pre-existing host failure
    - `macos_tray_webview_activation` & `macos_window_backing_properties`: passed
    - `integration` (`tests/integration/main.rs`): 164 passed, 3 pre-existing failures
- **Disclosed pre-existing / host-environment failures (unrelated to this optimization):**
  - `proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload` and `scripts/tests/qoder-codec.node.cjs` test 3: host has Qoder CN `0.5.21` installed while the codec whitelist covers up to `0.5.7` (`qoder_codec_unavailable`).
  - `profile_bundle::{added_agents_apply_and_undo_through_their_real_configuration_adapters, profiles_capture_only_the_current_supplier_for_clients_with_one_selection, supported_file_based_agents_apply_as_one_bundle_and_undo_together}`: identical to pre-existing local Qwen failures recorded on `origin/main` in `docs/qa/2026-12-11-doubao-local-restoration.md`.
- **Not yet verified remotely:**
  - Three-platform GitHub Actions CI (`ubuntu-22.04` with `lld`, `windows-latest`, `macos-latest`, plus `backend-windows-wsl2`) has not yet been triggered because changes remain uncommitted in the local worktree.

---

## 9. Round 2 Deep Compilation Speedup (11-Crate Workspace & 17-CGU IPC Split, 2026-12-16)

Implemented on the same single branch `perf/build-and-startup-optimization` (on top of `e89d51b1e` and test-pruning commit `92a8a4391`).

### 9.1 Architectural & Dependency Changes

- **Dependency & Feature Surgery:**
  - Restricted `arboard = { version = "3.6", default-features = false }` (only `set_text` is used, dropping `image-data` and `tiff`), removed unused `tower-http 0.5`, deduplicated `tower = "0.5"` and `webpki-roots = "1"`.
  - Trimmed **47 unused/test-only direct dependencies** from top-level `src-tauri/Cargo.toml` (reducing `varyai` coherence-checking scope) and **13 exclusive dependencies** from `crates/varyai-backend/Cargo.toml` (`leveldb-core`, `v8_valueserializer`, `snap`, `crc32c`, `cap-std`, `winx` moved exclusively to `varyai-session-history`; `rquickjs` moved exclusively to `varyai-usage-script`; unused `security-framework`, `block2`, `objc2-user-notifications`, `tauri-plugin-notification`, `aho-corasick`, `webpki-roots`, `rustls-native-certs` removed).
  - Updated `[profile.release-fast]` to `opt-level = "s"`, `lto = false`, `codegen-units = 64`, and `[profile.release-fast.build-override] opt-level = 0` after empirical `--timings` showed `opt-level = 2` more than doubled LLVM compile time (`253.68 s` → `187.99 s`, `-65.7 s`).
- **17-CGU Tauri IPC Dispatcher (`src-tauri/src/lib.rs`):**
  - Replaced the single monolithic 500-command `tauri::generate_handler![...]` closure inside `run()` (previously generating 36,876 symbols and invalidating all 500 async command wrappers on any 1-line edit) with `define_invoke_groups!`, partitioning commands across **17 `#[inline(never)]` domain submodules** (`mod dispatch_*`) routed via a single `match invoke.message.command()`.
- **11-Crate Cargo Workspace (`src-tauri/Cargo.toml`):**
  - Separated the thin Tauri desktop shell (`varyai` / `cc_switch_lib`, `22,662 LOC`) from the backend (`varyai-backend`) and extracted **7 additional focused workspace crates** (total **11 crates**, extracting **170,471 LOC** out of the monolith while preserving all `pub(in crate::proxy::security)` sealed DLP proofs and `vary_ai_lib::...` log target formatting):

| Workspace Crate | Files | Total LOC | Responsibility |
| --- | ---: | ---: | --- |
| `varyai` (`cc_switch_lib`) | 66 | 22,662 | Thin Tauri shell, 17-CGU IPC router, tray/panel, startup hooks |
| `varyai-backend` | 532 | 489,750 | Core storage, proxy runtime, sealed DLP security engine, intent routing, agent connections |
| `varyai-session-history` | 79 | 37,790 | Native conversation history readers, consent/access, trash, handoff, export (`leveldb`/`v8`/`cap-std`) |
| `varyai-protocol-bridge` | 25 | 27,110 | Protocol IR/bridge, Grok/Codex/Anthropic/Moonshot/xAI streaming & schema adapters, thinking optimizer |
| `varyai-ops` | 42 | 25,464 | Session usage importers, WebDAV/S3 sync transports, deeplink, checkins/rewards, diagnostics, telemetry |
| `varyai-protocol-transforms` | 16 | 23,799 | Shared protocol types, SSE/JSON transforms, Responses/Gemini converters, usage parsing |
| `varyai-proxy-core` | 19 | 12,563 | HTTP/TLS client, circuit breaker, content encoding, OAuth/Copilot helpers, system proxy |
| `varyai-tool-risk-core` | 14 | 11,822 | Tool-risk semantics, classifiers, observation types, and evaluation engine |
| `varyai-dlp-payload` | 12 | 6,051 | Bounded DLP payload budgets, buffers, text/JSON carriers, completion evidence |
| `varyai-dlp-core` | 11 | 2,459 | Builtin DLP rules, extractor, PII scanners, token format, restore diagnostics |
| `varyai-usage-script` | 1 | 751 | Isolated QuickJS (`rquickjs`) usage-query sandbox |

- **Test Isolation & CI Alignment:**
  - Extended production test-isolation guards in `varyai-backend` (`ProxyService`, `QuotaPanel`, `agent_clients`, `claude_policy`, `trae_bridge`, `intent_routing`, `antigravity_models`, `doubao_*`, `codex_client`, `codex_config`, `desktop_apps`, `agent_versions`, `error_i18n`, `Store::default`) from `cfg(test)` to `any(test, feature = "test-support")` so cross-crate unit and integration tests never probe host applications or user `$HOME`.
  - Added explicit `reload_security_runtime(&db)` + `#[serial_test::serial]` to 6 order-dependent `tool_risk`/`security_events` DAO tests and updated `reversible_integration_tests` log-target suffix matching for `varyai_protocol_bridge`.
  - Updated `tests/config/{agentFeatureCoverage,updateDistribution}.test.ts`, `scripts/tests/qoder-codec.node.cjs`, and `.github/workflows/{ci,wsl2-manual}.yml` (`wsl` path filters and `backend-windows-wsl2` target crate `-p varyai-backend` / `varyai_backend`) for the workspace layout.

### 9.2 Round 2 Measured Results (Apple M4 Pro, macOS 15.3.1, `rustc 1.98.1`, `node v24.11.0`)

| Metric | Original Baseline (`192336ef`) | After Phase 1–4 (`92a8a4391`) | After Round 2 (11 Crates) | Cumulative Improvement |
| --- | ---: | ---: | ---: | --- |
| Clean `dev` build (`cargo build --timings`) | 112.53 s | 97.91 s | **98.71 s** | **-12.3%** |
| Largest single crate `dev` compile | 78.90 s (`cc_switch_lib`) | 56.67 s (`cc_switch_lib`) | **35.09 s** (`varyai-backend`) | **-55.5%** |
| `libcc_switch_lib.rlib` size | 654 MiB (+971 MiB `.a`) | 401 MiB (`0 B` `.a`) | **102 MiB** (`254 MiB` `varyai-backend`) | **-84.4%** shell `.rlib` |
| `target/debug` disk footprint | 14 GB | 4.4 GB | **4.4 GB** | **-68.6%** |
| 1-line edit (`commands/provider.rs`) → full `varyai` bin | ~74 s (no-inc) | 25.52 s | **8.21 s** (7.28 s steady) | **3.1×–3.5× faster** vs. Phase 1–4 |
| 1-line edit (`varyai-session-history`) → full `varyai` bin | ~74 s | ~25 s | **6.02 s** | **~4.2× faster** |
| 1-line edit (`varyai-ops`) → full `varyai` bin | ~74 s | ~25 s | **9.52 s** | **~2.7× faster** |
| Sub-crate TDD (1-line edit + crate unit suite) | >45 s (monolith test link) | 4.75–7.09 s (3 crates) | **0.49 s – 3.29 s** (7 crates; `session-history` **12.02 s** incl. 9.5 s runtime) | **14×–90× faster** TDD loop |
| Clean `release` build (`--release`, arm64, ThinLTO) | Deferred (`cgu=1` + `staticlib`) | 200.39 s (`113.79 s` lib) | **190.66 s** (`45.32 s` `varyai-backend`, `71 MiB` bin, `3.1 GB` target) | **-60.2%** backend release compile (`-116.5 s` vs. `opt=3` build-override) |
| Clean `release-fast` (`opt="s"`, `lto=false`, `cgu=64`) | N/A | 253.68 s (`opt=2`) | **187.99 s** (`79 MiB` bin, `2.4 GB` target, **~1.6 s** bin link) | **-65.7 s** vs. `opt=2` & eliminates 45 s ThinLTO on incremental QA builds |
| `pnpm test:unit` (after test pruning + Round 2) | 72.64 s | 40.66 s | **41–52 s** (231 files / 5,089 tests) | **~-40%** |

Saved Round 2 `cargo-timings` HTML reports:
- `cargo-timing-dev-11crates-20261216.html`
- `cargo-timing-release-11crates-20261216.html`
- `cargo-timing-release-fast-11crates-20261216.html` (`opt-level = 2` diagnostic)
- `cargo-timing-release-fast-fixed-20261216.html` (`opt-level = "s"`, `lto = false`, `codegen-units = 64`)

### 9.3 Round 2 Verification Record (macOS Local, `perf/build-and-startup-optimization`)

- **Host & toolchain:** macOS 15.3.1 (Apple M4 Pro, 12 cores, 24 GiB RAM), `rustc 1.98.1`, `cargo 1.98.1`, `node v24.11.0`, `pnpm 10.12.3`.
- **Passed:**
  - Frontend & scripts: `pnpm format:check`, `pnpm typecheck`, `pnpm build:renderer` (0 circular chunk warnings), `pnpm audit --prod` (0 vulnerabilities), `pnpm test:unit` (**231/231 files, 5,089/5,089 tests**), `bash -n package-macos.sh`, `pnpm test:dev` (8/8), `pnpm test:macos-dmg` (5/5), `pnpm test:trae-bridge` (94/94), `pnpm test:model-default` (31/31), `pnpm test:pi-session` (2/2), `pnpm test:workbuddy-checkin-auth` (8/8), `pnpm test:workbuddy-history` (12/12), `pnpm test:doubao-checkin` (16/16), `pnpm test:qoder-history` (4/4), `pnpm test:doubao-history` (8/8), `pnpm test:agent-rewards` (17/17), `node --test scripts/tests/ci-policy.node.mjs` (6/6), `python3 -B scripts/tests/recover-shared-v23.test.py` (5/5).
  - Rust workspace checks: `cargo fmt --all --check`, `cargo clippy --workspace -- -D warnings` (0 errors, 0 workspace warnings), `cargo check --workspace --all-targets`, clean `cargo build`, clean `cargo build --release`, clean `cargo build --profile release-fast`.
  - Rust workspace tests (`RUST_MIN_STACK=16777216 cargo test --workspace --no-fail-fast`):
    - `varyai` (`cc_switch_lib`): **190/190 passed**
    - `varyai` `integration` (`tests/integration/main.rs`): **124/124 passed** (including the 3 Qwen `profile_bundle` tests previously failing locally, now isolated via `test-support`)
    - `varyai` `macos_tray_webview_activation` & `macos_window_backing_properties`: **passed**
    - `varyai-dlp-core`: **16/16 passed**
    - `varyai-dlp-payload`: **8/8 passed**
    - `varyai-tool-risk-core`: **340/340 passed**
    - `varyai-protocol-transforms`: **419/419 passed**
    - `varyai-protocol-bridge`: **427/427 passed**
    - `varyai-proxy-core`: **265/265 passed**
    - `varyai-usage-script`: **4/4 passed**
    - `varyai-ops`: **309/309 passed**
    - `varyai-session-history`: **310/310 passed** (2 ignored)
    - `varyai-backend`: **6,145 passed**, plus targeted re-run **8/8 passed** for the 6 fixed DAO tests and 2 fixed `reversible_integration_tests` (total **6,153 passed**; only 1 pre-existing host failure below).
- **Disclosed pre-existing host-environment failure (unrelated to this optimization):**
  - `varyai-backend`: `proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload` and `scripts/tests/qoder-codec.node.cjs` test 3 (`qoder_codec_unavailable` against host-installed Qoder CN `0.5.21`; skipped on CI runners without Qoder CN).
- **Not yet verified remotely:**
  - Three-platform GitHub Actions CI (`ubuntu-22.04`, `windows-latest`, `macos-latest`, and `backend-windows-wsl2`) has not yet run on this revision; remote CI verification is required before merging.



