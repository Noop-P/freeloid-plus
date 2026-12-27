<p align="center">
  <img src="assets/freeloid-logo-cropped.png" alt="Freeloid+ logo" width="220">
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/freeloid-wordmark-light.svg">
    <img alt="Freeloid+" src="assets/freeloid-wordmark-dark.svg" width="470">
  </picture>
</p>

<p align="center">
  <strong>Open-source vocal synthesizer and piano-roll arrangement editor, written in Rust.</strong><br>
  In-process UTAU, Synthesizer V, and VOCALOID6 engines in one fast native desktop workspace.
</p>

<p align="center">
 
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2024-000?logo=rust">
  <img alt="egui" src="https://img.shields.io/badge/UI-egui%200.37-222?logo=rust">
  <img alt="License" src="https://img.shields.io/badge/License-MIT%20%2F%20GPL--3.0-blue">
  <a href="https://freeloid.com/"><img alt="OG Website" src="https://img.shields.io/badge/Website-freeloid.com-dd3150"></a>
</p>

> [!NOTE]
> **Freeloid+** is a fork [Freeloid](https://github.com/irratium/freeloid) by one of the developers of Freeloid
> The README below was taken from the original repository [irratium/freeloid](https://github.com/irratium/freeloid)
> and edited for this fork. Fork repository: [Noop-P/freeloid-plus](https://github.com/Noop-P/freeloid-plus).
> Freeloid+ keeps the upstream `.loid` project format and the existing Freeloid data directories, so projects and installed voicebanks remain compatible.
>
> **Download:** prebuilt Windows and Linux executables are available in [Releases](https://github.com/Noop-P/freeloid-plus/releases).

---

> [!WARNING]
> Freeloid+ is a fork of Freeloid and inherits its early development stage. Features may be incomplete or experimental, so you may encounter bugs, crashes, missing functionality, compatibility problems, and breaking changes.
>
> Please report Freeloid+ bugs and ideas in the [fork issue tracker](https://github.com/Noop-P/freeloid-plus/issues). Issues about the original project belong to [irratium/freeloid](https://github.com/irratium/freeloid/issues).

## Overview

**Freeloid+** is a fork [Freeloid](https://github.com/irratium/freeloid) by one of the developers of Freeloid  — a free, open-source desktop vocal synthesizer and piano-roll arrangement editor written in Rust. It brings **UTAU**, **Synthesizer V**, and **VOCALOID6** together in one native workspace: import vocal projects, arrange parts and audio, shape lyrics, phonemes, pitch, vibrato and expression curves, play the engine-rendered keyboard, and bounce a finished mix — without external resampler executables, DLLs, or renderer subprocesses.

Designed for speed and a familiar editor workflow inspired by [OpenUtau](https://github.com/openutau/OpenUtau), Freeloid+ streams phrase rendering on background workers, keeps hot caches bounded, and updates the mix live while you edit. Whether you are tuning a UTAU voicebank, writing for a Synthesizer V voice, or working with VOCALOID6 packages, everything stays inside a single desktop application.

Explore the original project, downloads, engine progress, and news at **[freeloid.com](https://freeloid.com/)**. This fork lives at **[github.com/Noop-P/freeloid-plus](https://github.com/Noop-P/freeloid-plus)**.

- **Three voice engines in one workspace:** UTAU, Synthesizer V, and VOCALOID6.
- **Fast, exact keyboard preview:** every piano key renders its real pitch through the active engine.
- **Non-blocking phrase rendering:** phrases are prepared, cached, and streamed to a persistent audio output stream.
- **Broad format support:** import, edit, and export across UTAU, VOCALOID, Synthesizer V, CeVIO, TuneLab, Piapro, VoiSona, MusicXML, MIDI, and more.
- **Expressive editing:** phonemes, pitch curves, vibrato, expression lanes, audio clips, and per-note overrides.

---

## Freeloid+ changes

Freeloid+ builds on the upstream Freeloid editor with these additions:

- **Russian and English interface:** choose the language in **Settings** (the gear button in the right rail). On first launch Freeloid+ detects the system language automatically: Russian locales start in Russian, and every non-Russian locale starts in English. The choice is saved in `ui-settings.json`.
- **EZ mode and Auto-Assist:** a simplified mode for beginners with only the basic tools. Auto-Assist automatically aligns yellow pitch curves back to their notes after notes are moved, transposed, or imported, however far the curves were shifted.
- **Data-loss protection:** unsaved changes are tracked (the window title shows `*`). Closing, creating a new project, or opening another project prompts **Save / Discard / Cancel** when there are unsaved changes. A background autosave runs atomically every 20 seconds to the user data directory, and after a crash Freeloid+ offers to restore the autosaved project or continue the last saved project.
- **Piano-roll improvements:** right-mouse-button drag selects notes like Ctrl-drag (right-click still selects one note and opens the context menu), `Ctrl+C` / `Ctrl+X` / `Ctrl+V` work for notes, and pasted notes land at the mouse cursor tick (or the playhead when the cursor is outside the roll).
- **Stability fixes:** the phoneme lane safely skips stale phoneme groups after notes are deleted in the same frame instead of panicking on a slice index (the `src/piano.rs` crash fixed upstream in this fork).
- **Lyrics helper:** a small lyrics demo splits text into syllables, transliterates Cyrillic into Latin letters, and assigns syllables to selected notes or the whole part.

The interface language can also be switched at any time from **Settings → Interface language**; selecting **Auto (system)** restores automatic detection on the next start.

---

## Engines

| Engine | ID | Highlights |
| --- | --- | --- |
| <img src="assets/utau.png" width="32" height="32" alt="UTAU icon"> **UTAU** | `utau` | Rust UTAU / WORLD / worldline renderer. Loads UTAU voicebanks (`character.txt` / `character.yaml`, `oto.ini`, aliases, colors), supports Default, Japanese VCV, CVVC, and Presamp phonemizers, UTAU expression flags, phrase rendering, and bounded LRU caches. |
| <img src="assets/synthv.png" width="32" height="32" alt="Synthesizer V icon"> **Synthesizer V** | `synthv` | Embedded in-process SynthV runtime (DNNI voice models). Imports `.svpk` voicebanks, renders phrases with neural networks and vocoder, supports lyric/phoneme languages from the loaded voice, auto language detection, style weights, acoustic/pitch seeds, model identity, and voice settings. |
| <img src="assets/v6.png" width="32" height="32" alt="VOCALOID6 icon"> **VOCALOID6** | `v6` | In-process Rust port of the OpenV6 renderer. Imports VOCALOID6 voicebank ZIP packages (`v6.yaml`, `bank.json`, `.vtb2`, `.vpit`, `.vtmg`), supports Japanese / English / Chinese, speaker selection, AI parameters, vibrato, breaths, and runtime AVX2/FMA dispatch with a scalar fallback. |

Shared engine infrastructure:

- **`freeloid-g2p`** — shared English CMUdict + neural ONNX grapheme-to-phoneme model used by both SynthV and VOCALOID6, plus language auto-detection helpers.
- **`freeloid-engine-api`** — neutral engine contract for voices, settings, phrase rendering, and keyboard preview.
- **Bounded caches** — phrases, voice models, samples, and analysis results use LRU limits to keep memory usage predictable.
- **Live playback** — phrases stream into a persistent `cpal` output stream; mute, solo, level, and pan update without restarting playback.

---

## Editing workflow

### Arrangement

- Multi-track arrangement with voice parts and audio clips.
- Drag-and-drop import for project files, voicebank archives, and audio/video files.
- Move, resize, duplicate, and delete parts; drag audio clips, trim source regions, and adjust fade in/out.
- Track level, pan, mute, and solo with live playback updates.
- Loop playback, metronome, follow-notes navigation, undo/redo (100 steps), and single-instance file opening.

### Piano roll

- Vertical piano keyboard with accurate hitboxes and an engine-rendered preview on every key.
- Drag across keys for glissando preview; nearby tones are prefetched in the background and cached.
- Add, move, resize, transpose, copy/cut/paste, merge, and delete notes.
- Pitch editing tools: freehand pitch, line, S-curve, sine wave, smoothing, pitch points, and note vibrato envelopes.
- Phoneme lane, expression lanes, and continuous curves (`vel`, `vol`, `atk`, `dec`, `mod`, `alt`, `shft`, `dyn`, `pitd`, `vibrato`), including indexed phoneme expressions and curve transform tools.
- Per-note lyric/phoneme overrides and per-note language overrides.
- Note inspector for lyric, pitch, timing, length, tuning, phonemes, and expressions.

### Voicebanks

Voicebanks are scanned automatically from the per-user data directory and can be installed from the singer picker by dropping files or ZIP/SVPK archives:

| Platform | Voicebank directory |
| --- | --- |
| Linux | `~/.local/share/freeloid/voicebanks` |
| macOS | `~/Library/Application Support/Freeloid/voicebanks` |
| Windows | `%LOCALAPPDATA%\Freeloid\voicebanks` |

Supported package types:

- **UTAU:** voicebank folders or ZIP archives with `character.txt`/`character.yaml`, `oto.ini`, samples, and optional portraits.
- **Synthesizer V:** `.svpk` archives and `voice.nofs` models.
- **VOCALOID6:** voicebank ZIP archives containing `v6.yaml` and `bank.json` packages.

- **Online voicebank catalog:** open **Tools → Voicebank catalog…** to browse published UTAU, SynthV and VOCALOID6 voicebanks and install them directly. Downloaded catalog voicebanks are checked for updates in the background (one lightweight request, cached for several hours) and can be updated with one click; update notices also appear in the toolbar.

Voicebanks are not bundled with Freeloid+; install only content you are licensed to use.

---

## Playback and keyboard preview

- Every key press triggers a real engine render at the exact target pitch, not a pitch-shifted reference sample.
- The preview uses an LRU cache of up to 64 rendered tones and prefetches nearby keys in the background.
- A key press that arrives while its sample is still rendering starts automatically when ready.
- Active notes and pressed keys are highlighted during playback and editing.
- Audio output uses a persistent `cpal` stream for low-latency keyboard response and smooth track updates.

---

## Import and export

Freeloid+ uses its own normalized project model. Importers read external projects into Freeloid+; exporters build target files from the current model. If a target format cannot represent a feature, export reports the limitation instead of silently discarding data.

### Project and vocal formats

| Format | Extensions | Import | Export |
| --- | --- | --- | --- |
| Freeloid+ Project | `.loid` | ✅ | ✅ |
| OpenUtau Project | `.ustx` | ✅ | ✅ |
| UTAU Sequence | `.ust` | ✅ | ✅ |
| VOCALOID VSQX | `.vsqx` | ✅ | ✅ |
| VOCALOID VPR | `.vpr` | ✅ | ✅ |
| VOCALOID VSQ | `.vsq` | ✅ | ✅ |
| VOCALOID VSPX | `.vspx` | ✅ | ✅ |
| Synthesizer V SVP | `.svp` | ✅ | ✅ |
| Synthesizer V S5P | `.s5p` | ✅ | ✅ |
| CeVIO CCS | `.ccs` | ✅ | ✅ |
| TuneLab TLP | `.tlp` | ✅ | ✅ |
| Piapro Studio PPSF | `.ppsf` | ✅ | ✅ |
| UtaFormatix UFData | `.ufdata` | ✅ | ✅ |
| Dreamtonics DV | `.dv` | ✅ | ✅ |
| VoiSona TSSln | `.tssln` | ✅ | ✅ |
| MusicXML | `.musicxml`, `.xml` | ✅ | ✅ |
| MIDI | `.mid`, `.midi` | ✅ | ✅ |

### Audio

- **Import as audio clips/tracks:** WAV, MP1/MP2/MP3, OGG/OGA, FLAC, AAC, M4A, MP4, AIFF/AIF, CAF, WebM, MKV, MOV, M4V.
- **Bounce to WAV:** choose any subset of tracks in the Bounce panel, render non-blocking with live progress, up to 10 minutes. Native SynthV/VOCALOID6 sessions export stereo float WAV; UTAU sessions export mono 16-bit PCM at 44.1 kHz.

### Command-line rendering

Freeloid+ can render any supported project format to WAV without opening the editor:

```sh
freeloid --render --engine <engine> --voice <voice> --project <project> --output out.wav
```

- `--project` accepts any importable project format (see the table above).
- `--engine` accepts any engine id or name registered by Freeloid+; `--help` prints the current list.
- `--voice` accepts an installed voice name, a voicebank folder name, or a path to a voicebank folder/model. If omitted, voices are resolved from the project's saved singer names.
- `--track <N>` renders only the 1-based track number; `--voicebank` is an alias for `--voice`.
- `freeloid --list-voices [--engine <engine>]` lists installed voices; `freeloid --help` prints all options.
- The legacy positional form `freeloid --render <project> <voicebank> <output.wav> [track]` remains supported.

---

## Build

### Prerequisites

- Rust toolchain with **Rust 2024 edition** support (Rust 1.85+).
- A working graphics/audio desktop environment for running the app.
- For Windows builds: MinGW-w64; Linux→Windows cross-builds also use Wine and LLVM's `llvm-dlltool`.

### Linux

```sh
./build.sh
```

Builds the full workspace in release mode with the lockfile and stages the binary at `build/freeloid`.

### Windows

```powershell
./build-windows.ps1
```

From Linux, build a compact Windows GNU binary with:

```sh
FREELOID_MINGW64=/path/to/mingw64 ./build-windows-wine.sh
```

Both Windows scripts stage `build/freeloid.exe` (on Windows the existing `build\freeloid.exe` is overwritten). The on-disk executable and crate names stay `freeloid` for compatibility with existing shortcuts, scripts, and single-instance data; the window title, dialogs, and README use the **Freeloid+** name.

### Version and release assets

`VERSION` contains the app's integer version (for example `1`). `build.rs` reads it and exposes it to Rust as `FREELOID_VERSION`; the app uses that for display and update checks. Release staging keeps the `freeloid` binary name described above.

### Development checks

```sh
cargo test --workspace
cargo fmt --all -- --check
git diff --check
```

Development and test profiles disable debug info and incremental compilation via `.cargo/config.toml`, keeping `target/` small.

---

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+N` / `Ctrl+O` / `Ctrl+S` | New / open / save project |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Space` | Play / pause |
| `Delete` / `Backspace` | Delete selected notes |
| `Insert` | Insert note |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste notes |
| `Enter` | Edit selected note lyric |
| `P` | Toggle snap |
| `Q` / `E` | Zoom time out / in |
| `A` / `D` | Scroll horizontally |
| `←` / `→` | Select previous / next note |
| `↑` / `↓` | Transpose selected notes by semitone |
| `Ctrl+←/→` / `Alt+←/→` | Move / resize selected notes by snap step |
| `Shift+←/→` | Extend note selection |
| `1`–`5` / `Shift+1`–`5` | Select / draw / erase / knife / pitch tools |
| `U` / `I` / `O` / `L` / `R` | Toggle vibrato / pitch / phonemes / expressions / final pitch |
| `Shift+M` / `Shift+S` | Mute / solo selected track |
| `Alt+1`–`Alt+0` | Select expression parameter |
| `Home` / `End` | Seek to part start / end |

---

## Repository layout

```text
.
├── src/                    # Desktop app, editor, rendering, mixing, format adapters
│   ├── i18n.rs             # Runtime language selection (RU/EN) and error translation
│   ├── i18n_ru.rs          # Generated Russian dictionary
│   ├── i18n_en.rs          # Generated English dictionary
│   ├── data_safety.rs      # Autosave, atomic writes, crash recovery metadata
│   └── app_safety.rs       # Unsaved-change, recovery, and close prompts
├── engine-api/             # Engine-neutral contracts
├── engines/
│   ├── utau/               # UTAU / WORLD voicebank engine
│   ├── synthv/             # Embedded Synthesizer V runtime
│   ├── v6/                 # Embedded VOCALOID6 runtime
│   └── g2p/                # Shared English G2P model and language helpers
├── scripts/l10n/           # TSV translation sources and dictionary generator
├── assets/                 # Logos, icons, UI font, embedded assets
├── vendor/winit/           # Patched winit dependency
├── build.sh                # Linux release build
├── build-windows.ps1       # Windows build
└── build-windows-wine.sh   # Linux→Windows cross-build
```

---

## Licensing and attribution

Freeloid+ is a community fork of Freeloid and is distributed under the same **MIT AND GPL-3.0-only** license; see [LICENSE](LICENSE). Original Freeloid copyright and attribution belong to the upstream project [irratium/freeloid](https://github.com/irratium/freeloid).

Third-party sources and derivative notices are documented in [ATTRIBUTION.md](ATTRIBUTION.md) and inside each engine crate:

- **Interface:** based on the [OpenUtau](https://github.com/openutau/OpenUtau) interface and workflow.
- **UTAU / WORLD:** [OpenUtau](https://github.com/openutau/OpenUtau), [WORLD](https://github.com/mmorise/World) — see `engines/utau/NOTICE.md`.
- **Synthesizer V:** [OpenSV](https://github.com/MetaMikuAI/OpenSV), [rynthv](https://github.com/cubeww/rynthv) — see `engines/synthv/NOTICE.md`.
- **VOCALOID6:** [BudweiserLinuxPort](https://github.com/zeniadiemond-coder/BudweiserLinuxPort) — see `engines/v6/NOTICE.md`.
- **G2P assets:** CMUdict and OpenSV — see `engines/g2p/NOTICE.md`.
- **UI font:** Inter, SIL Open Font License 1.1 — see `assets/fonts/OFL-Inter.txt`.

---

## README source

This README was taken from the original Freeloid repository: **[https://github.com/irratium/freeloid](https://github.com/irratium/freeloid)**. It was copied and edited for **Freeloid+** ([https://github.com/Noop-P/freeloid-plus](https://github.com/Noop-P/freeloid-plus)).
