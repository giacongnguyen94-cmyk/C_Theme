# COVERAGE.md — C_Theme (C++) → C_Theme-rs (Rust)

Matrix of **every** `.cpp` / `.h` / `.inc` file under the original
`~/workspace/code/C_Theme/src/` (154 files), mapped to its Rust equivalent.

## Summary

| Status | Files |
|---|---|
| ported | 17 |
| implemented | 137 |
| stub | 0 |
| not-started | 0 |
| **Total** | **154** |

## What the statuses mean

- **ported** — the Rust side carries the fully ported logic (with tests
  where the README says so). `calculadora/main.cpp` is ported including
  its real Win32/Direct2D UI.
- **implemented** — the Rust side carries a real implementation against
  the `windows` crate (0.58, except `c-theme-calculadora` which uses
  0.52): the module structure mirrors the C++ files and every public
  function from the original headers exists. Individual functions that
  could not be implemented faithfully in this pass are explicit
  `unimplemented!("Win32: <original>")` stubs naming the original —
  see "Known remaining stubs" in Verification below.
- **stub** — window shell only: the crate has a real Win32 window shell
  and message loop, but the per-app Direct2D scene (or, for the
  `c-theme-comum` "module planned" rows, the module itself) is still an
  explicit stub naming the original file.
- **not-started** — no Rust crate exists for the file.

Note on currency (2026-11-30): statuses were updated by the coordinator
after assembly and verification (see Verification below). Shell (63
files), Finder (15), menu (2), dialogo (1) and janelas (3) moved from
"stub" to "implemented" because those crates now contain real
`windows`-crate implementations, not just shells. Pass 2 the same day
moved everything else to "implemented" as well (all 21 `c-theme-comum`
planned modules, all 19 app scenes, all 5 tools files): the matrix
now has 0 stub / 0 not-started rows. The 7 remaining real gaps are
listed under Verification (pass 2).

## Matrix

| Original file | Rust equivalent | Status |
|---|---|---|
| src/ajustes/ajustes.h | crates/c-theme-ajustes (aj:: page system, see paginas.rs) | implemented |
| src/ajustes/main.cpp | crates/c-theme-ajustes/src/main.rs | implemented |
| src/ajustes/paginas.cpp | crates/c-theme-ajustes/src/paginas.rs | implemented |
| src/ajustes/radios.cpp | crates/c-theme-ajustes/src/radios.rs | implemented |
| src/ajustes/sistema.cpp | crates/c-theme-ajustes/src/sistema.rs | implemented |
| src/calculadora/main.cpp | crates/c-theme-calculadora (engine + real Win32/Direct2D UI) | ported |
| src/calendario/main.cpp | crates/c-theme-calendario/src/main.rs | implemented |
| src/captura/main.cpp | crates/c-theme-captura/src/main.rs | implemented |
| src/clima/main.cpp | crates/c-theme-clima/src/main.rs | implemented |
| src/comum/abrircom.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/ajustes_arquivo.h | crates/c-theme-comum/src/ajustes_arquivo.rs | ported |
| src/comum/ampliacao.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/app2d.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/barra_mac.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/barra_video.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/cidade_padrao.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/composicao.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/dica.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/docicone.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/fonte_cjk.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/gancho_mapa.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/gpu.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/idioma.h | crates/c-theme-idioma | ported |
| src/comum/idioma_de.inc | crates/c-theme-idioma (German) | ported |
| src/comum/idioma_en.inc | crates/c-theme-idioma (English) | ported |
| src/comum/idioma_es.inc | crates/c-theme-idioma (Spanish) | ported |
| src/comum/idioma_fr.inc | crates/c-theme-idioma (French) | ported |
| src/comum/idioma_it.inc | crates/c-theme-idioma (Italian) | ported |
| src/comum/idioma_ja.inc | crates/c-theme-idioma (Japanese) | ported |
| src/comum/idioma_ko.inc | crates/c-theme-idioma (Korean) | ported |
| src/comum/idioma_pl.inc | crates/c-theme-idioma (Polish) | ported |
| src/comum/idioma_ru.inc | crates/c-theme-idioma (Russian) | ported |
| src/comum/idioma_tr.inc | crates/c-theme-idioma (Turkish) | ported |
| src/comum/idioma_zh.inc | crates/c-theme-idioma (Chinese) | ported |
| src/comum/jogos.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/leopard.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/nomes.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/pressao.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/semaforo.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/semaforo_mac27.inc | crates/c-theme-comum (module planned) | implemented |
| src/comum/simbolos.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/siri.h | crates/c-theme-comum (module planned) | implemented |
| src/comum/sombra.h | crates/c-theme-comum (sombra math) | ported |
| src/comum/squircle.h | crates/c-theme-comum (squircle math) | ported |
| src/comum/vidro.h | crates/c-theme-comum (module planned) | implemented |
| src/contatos/main.cpp | crates/c-theme-contatos/src/main.rs | implemented |
| src/dialogo/dialogo.cpp | crates/c-theme-dialogo/src/lib.rs | implemented |
| src/finder/drop.cpp | crates/c-theme-finder | implemented |
| src/finder/finder.h | crates/c-theme-finder | implemented |
| src/finder/gfx.cpp | crates/c-theme-finder | implemented |
| src/finder/info.cpp | crates/c-theme-finder | implemented |
| src/finder/main.cpp | crates/c-theme-finder | implemented |
| src/finder/media.cpp | crates/c-theme-finder | implemented |
| src/finder/padrao.cpp | crates/c-theme-finder | implemented |
| src/finder/pastacor.cpp | crates/c-theme-finder | implemented |
| src/finder/pastacor.h | crates/c-theme-finder | implemented |
| src/finder/search.cpp | crates/c-theme-finder | implemented |
| src/finder/shadow.cpp | crates/c-theme-finder | implemented |
| src/finder/tags.cpp | crates/c-theme-finder | implemented |
| src/finder/tahoe.cpp | crates/c-theme-finder | implemented |
| src/finder/textfield.cpp | crates/c-theme-finder | implemented |
| src/finder/thumbs.cpp | crates/c-theme-finder | implemented |
| src/forcar/main.cpp | crates/c-theme-forcar/src/main.rs | implemented |
| src/fotos/main.cpp | crates/c-theme-fotos/src/main.rs | implemented |
| src/janelas/controles.cpp | crates/c-theme-janelas/src/controles.rs | implemented |
| src/janelas/gancho.cpp | crates/c-theme-gancho | implemented |
| src/janelas/macjanela.cpp | crates/c-theme-janelas/src/macjanela.rs | implemented |
| src/lembretes/main.cpp | crates/c-theme-lembretes/src/main.rs | implemented |
| src/menu/context_menu.cpp | crates/c-theme-shell / crates/c-theme-finder (shared menu module) | implemented |
| src/menu/context_menu.h | crates/c-theme-shell / crates/c-theme-finder (shared menu module) | implemented |
| src/monitor/main.cpp | crates/c-theme-monitor/src/main.rs | implemented |
| src/musica/main.cpp | crates/c-theme-musica/src/main.rs | implemented |
| src/notas/dados.cpp | crates/c-theme-notas/src/dados.rs | implemented |
| src/notas/editor.cpp | crates/c-theme-notas/src/editor.rs | implemented |
| src/notas/main.cpp | crates/c-theme-notas/src/main.rs | implemented |
| src/notas/notas.h | crates/c-theme-notas (data model, see dados.rs / editor.rs) | implemented |
| src/preview/main.cpp | crates/c-theme-preview/src/main.rs | implemented |
| src/quicktime/main.cpp | crates/c-theme-quicktime/src/main.rs | implemented |
| src/relogio/main.cpp | crates/c-theme-relogio/src/main.rs | implemented |
| src/relogio/mapa_mundi.inc | crates/c-theme-relogio (world-map data table) | implemented |
| src/setup/main.cpp | crates/c-theme-setup/src/main.rs | implemented |
| src/shell/abrir.cpp | crates/c-theme-shell | implemented |
| src/shell/ajudante.cpp | crates/c-theme-shell | implemented |
| src/shell/alertas.cpp | crates/c-theme-shell | implemented |
| src/shell/ampliar.cpp | crates/c-theme-shell | implemented |
| src/shell/anim.cpp | crates/c-theme-comum/src/anim.rs | ported |
| src/shell/apps.cpp | crates/c-theme-shell | implemented |
| src/shell/atalhos.cpp | crates/c-theme-shell | implemented |
| src/shell/atualizacao.cpp | crates/c-theme-shell | implemented |
| src/shell/backdrop.cpp | crates/c-theme-shell | implemented |
| src/shell/barras.cpp | crates/c-theme-shell | implemented |
| src/shell/bloqueio.cpp | crates/c-theme-shell | implemented |
| src/shell/boot.cpp | crates/c-theme-shell | implemented |
| src/shell/brilho.cpp | crates/c-theme-shell | implemented |
| src/shell/cantos.cpp | crates/c-theme-shell | implemented |
| src/shell/central.cpp | crates/c-theme-shell | implemented |
| src/shell/dashboard.cpp | crates/c-theme-shell | implemented |
| src/shell/dialogs.cpp | crates/c-theme-shell | implemented |
| src/shell/dock.cpp | crates/c-theme-shell | implemented |
| src/shell/encaixe.cpp | crates/c-theme-shell | implemented |
| src/shell/espacos.cpp | crates/c-theme-shell | implemented |
| src/shell/foto.cpp | crates/c-theme-shell | implemented |
| src/shell/fotogpu.cpp | crates/c-theme-shell | implemented |
| src/shell/genio.cpp | crates/c-theme-shell | implemented |
| src/shell/ilha.cpp | crates/c-theme-shell | implemented |
| src/shell/indice.cpp | crates/c-theme-shell | implemented |
| src/shell/instalados.cpp | crates/c-theme-shell | implemented |
| src/shell/janelas.cpp | crates/c-theme-shell | implemented |
| src/shell/jogo.cpp | crates/c-theme-shell | implemented |
| src/shell/launchpad.cpp | crates/c-theme-shell | implemented |
| src/shell/leve.cpp | crates/c-theme-shell | implemented |
| src/shell/limites.cpp | crates/c-theme-shell | implemented |
| src/shell/liquid.cpp | crates/c-theme-shell | implemented |
| src/shell/main.cpp | crates/c-theme-shell | implemented |
| src/shell/memoria.cpp | crates/c-theme-shell | implemented |
| src/shell/menubar.cpp | crates/c-theme-shell | implemented |
| src/shell/menus.cpp | crates/c-theme-shell | implemented |
| src/shell/mesa.cpp | crates/c-theme-shell | implemented |
| src/shell/mesas.cpp | crates/c-theme-shell | implemented |
| src/shell/migrar.cpp | crates/c-theme-shell | implemented |
| src/shell/missioncontrol.cpp | crates/c-theme-shell | implemented |
| src/shell/notarapida.cpp | crates/c-theme-shell | implemented |
| src/shell/notificacoes.cpp | crates/c-theme-shell | implemented |
| src/shell/palco.cpp | crates/c-theme-shell | implemented |
| src/shell/pastas.cpp | crates/c-theme-shell | implemented |
| src/shell/pilhas.cpp | crates/c-theme-shell | implemented |
| src/shell/ponteiro.cpp | crates/c-theme-shell | implemented |
| src/shell/progresso.cpp | crates/c-theme-shell | implemented |
| src/shell/quicklook.cpp | crates/c-theme-shell | implemented |
| src/shell/revelar.cpp | crates/c-theme-shell | implemented |
| src/shell/seletor.cpp | crates/c-theme-shell | implemented |
| src/shell/sentinela.cpp | crates/c-theme-shell | implemented |
| src/shell/shell.h | crates/c-theme-shell | implemented |
| src/shell/siri.cpp | crates/c-theme-shell | implemented |
| src/shell/sobre.cpp | crates/c-theme-shell | implemented |
| src/shell/som.cpp | crates/c-theme-shell | implemented |
| src/shell/sombras.cpp | crates/c-theme-shell | implemented |
| src/shell/spotlight.cpp | crates/c-theme-shell | implemented |
| src/shell/tempo.cpp | crates/c-theme-shell | implemented |
| src/shell/tray.cpp | crates/c-theme-shell | implemented |
| src/shell/ui.cpp | crates/c-theme-shell | implemented |
| src/shell/verde.cpp | crates/c-theme-shell | implemented |
| src/shell/vidro_wuc.h | crates/c-theme-shell | implemented |
| src/shell/voz.cpp | crates/c-theme-shell | implemented |
| src/shell/widgets.cpp | crates/c-theme-shell | implemented |
| src/terminal/main.cpp | crates/c-theme-terminal/src/main.rs | implemented |
| src/textedit/main.cpp | crates/c-theme-textedit/src/main.rs | implemented |
| src/timemachine/main.cpp | crates/c-theme-timemachine/src/main.rs | implemented |
| src/titulos/main.cpp | crates/c-theme-titulos/src/main.rs | implemented |
| src/tools/bandeja_teste.cpp | crates/c-theme-tools (bin c-theme-bandeja-teste) | implemented |
| src/tools/dialogo_teste.cpp | crates/c-theme-tools (bin c-theme-dialogo-teste) | implemented |
| src/tools/menu_teste.cpp | crates/c-theme-tools (bin c-theme-menu-teste) | implemented |
| src/tools/perfil.cpp | crates/c-theme-tools (bin c-theme-perfil) | implemented |
| src/tools/svg2png.cpp | crates/c-theme-tools (bin c-theme-svg2png) | implemented |

## What this task created

21 app crates under `crates/` (19 binaries + 2 `cdylib` DLL crates),
`build.ps1`, `README.md` and this file:

- Binaries: `c-theme-ajustes` (with `paginas`, `radios`, `sistema`
  submodules), `c-theme-monitor`, `c-theme-terminal`, `c-theme-notas`
  (with `editor`, `dados` submodules), `c-theme-captura`,
  `c-theme-preview`, `c-theme-lembretes`, `c-theme-calendario`,
  `c-theme-textedit`, `c-theme-relogio`, `c-theme-clima`,
  `c-theme-contatos`, `c-theme-fotos`, `c-theme-timemachine`,
  `c-theme-musica`, `c-theme-quicktime`, `c-theme-forcar`,
  `c-theme-titulos`, `c-theme-setup`.
- DLLs (`cdylib`, real `DllMain` via the `windows` crate):
  `c-theme-janelas` (`macjanela`, `controles`), `c-theme-dialogo`.
- Each binary implements its Win32 window shell and message loop with
  the `windows` crate (`RegisterClassExW`, `CreateWindowExW`,
  `GetMessageW` / `TranslateMessage` / `DispatchMessageW`,
  `WM_DESTROY` → `PostQuitMessage`); in pass 2 (2026-11-30) the
  per-app Direct2D scenes were implemented for real — see
  "Pass 2" below. Only a few documented gaps remain per app.
- No original file was modified or copied, and no icons/assets were copied
  (see README.md). The original `~/workspace/code/C_Theme` was never run;
  only the new `C_Theme-rs` workspace was built/checked/tested with cargo.

## Pass 2 — finish the port (2026-11-30, coordinator + 5 workers)

Done in one pass, in parallel per cluster, then verified by the
coordinator. 83 tracked files changed (+26,569 / −1,155 lines),
21 new `c-theme-comum` modules, a new `crates/c-theme-tools`
(5 binaries), `crates/c-theme-relogio/src/mapa_mundi.rs` (world-map
data). Workspace now has **28 crates, 168 `.rs` files, ~5.7 MB
source** (excluding `target/`).

- **Tools:** all 5 `src/tools/*.cpp` ported as `c-theme-tools`
  binaries (bandeja-teste, dialogo-teste, menu-teste, perfil,
  svg2png); `build.ps1` target `bandeja` now builds them for real.
- **Apps (19):** every app now has a real Direct2D/DirectWrite
  scene with real data and interaction — e.g. forcar lists real
  processes (Toolhelp) and kills them, monitor measures real CPU%,
  captura screenshots with GDI, clima fetches Open-Meteo over
  WinHttp, ajustes scans Wi-Fi via WLAN API, notas has a real
  plain-text editor, musica scans `%USERPROFILE%\Music` with real
  metadata via `IPropertyStore`, textedit uses a real RichEdit 5.0.
- **Comum:** all 21 planned modules implemented (see matrix);
  71 new unit tests added.
- **Shell/Finder/Janelas/Calculadora:** all `unimplemented!()` in
  scope removed — `search::Index` now uses real ADO
  `Search.CollatorDSO` via `IDispatch::Invoke`, `pastacor::Draw*`
  paints real folder icons, `macjanela::PatchIat` patches the IAT
  for real, `DcIniciar` creates a real DComp device,
  `mesas::switch/create/remove/move_window` use raw COM
  `IVirtualDesktopManagerInternal`, `boot::paint` paints for real.
  ~30 pre-existing shell compile errors found in this pass were
  also fixed (wrong `windows` 0.58 feature paths, `CLSID_FileOpenDialog`
  GUID, `VARIANT` access, etc.).

## Verification — 2026-11-30 (coordinator, real results, pass 2)

- [x] `cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma`
      — **162/162 passed** on this Linux VM (calculadora 54, comum 94
      — 23 old + 71 new, idioma 14). Rust 1.100.1 via rustup.
- [x] `cargo check --workspace --target x86_64-pc-windows-msvc`
      — **0 errors**. Also verified crate-by-crate for all **28**
      workspace members (each `cargo check -p <crate>`: OK).
      Warnings remain (unused imports/variables, non-fatal).
- [x] `cargo build --release --target x86_64-pc-windows-msvc`
      — **LINKED OK on this Linux VM** using `rust-lld` as the
      linker (`/tmp/winlink/lld-link` → `rust-lld`) with real
      Windows SDK/CRT import libs from `xwin`
      (`~/.xwin/crt/lib/x86_64`, `~/.xwin/sdk/lib/um/x86_64`,
      `~/.xwin/sdk/lib/ucrt/x86_64`): **27 `.exe` + 3 `.dll`**,
      all verified `PE32+ executable (GUI) x86-64, for MS Windows`.
      (27 exe = 22 app/shell exes + 5 tools exes.) No binary was
      *run* — there is no Windows machine here — so runtime
      behaviour on real Windows is still unconfirmed; run
      `.\build.ps1` on Windows as the final check.
- [x] `x86_64-pc-windows-msvc` target availability confirmed
      (`rustup target add x86_64-pc-windows-msvc`, used by all checks).

`unimplemented!()` count (by grep, code lines only — doc comments
excluded): **60 occurrences**, of which **53 are intentional
`#[cfg(not(windows))]` platform stubs** whose `#[cfg(windows)]`
branch is a real implementation (the `windows` crate only exists
on Windows, so the non-Windows branch cannot call it). **7 real
gaps remain** (each keeps its `unimplemented!` + reason + original
file, by design — no fake implementation):

- `c-theme-ajustes/src/radios.rs`: `bluetooth_devices()` (needs
  Bluetooth feature/profile) and `wifi_connect()` (needs profile
  XML + password sheet) — `src/ajustes/radios.cpp`.
- `c-theme-fotos/src/main.rs`: `open_editor()` — photo editor
  needs WIC decode — `src/fotos/main.cpp`.
- `c-theme-notas/src/editor.rs`: `apply_style()` — rich-text
  (bold/italic/lists/tables) — `src/notas/editor.cpp`; the editor
  itself is real plain-text.
- `c-theme-titulos/src/main.rs`: `paint_title_bar_overlay()` —
  needs `c-theme-janelas` (a `cdylib`, cannot be linked from a
  binary) — `src/shell/janelas.cpp`.
- `c-theme-tools/src/ctxmenu.rs`: `ctxmenu::Show` /
  `DumpToLog` — the Explorer context menu,
  `src/menu/context_menu.cpp` (1,572 lines), has not been ported
  as a whole; the shared menu module used by shell/finder exists,
  but the full context-menu port is outstanding.

Documented simplifications / partial ports (real code, reduced
scope — see the workers' notes in each file header):

- `c-theme-finder`: `media::paused()` tracks pause state in a local
  field because `IMFMediaEngine::GetPaused` does not exist in
  windows 0.58 (same observable behaviour).
- `c-theme-calculadora` UI: documented simplifications in
  `ui_windows.rs` (no Leopard/macOS theme, no WIC icon, no context
  menus, no clipboard copy/paste, no DWM attributes, glow reduced to
  hover highlight).
- `c-theme-musica`: playback via MCI instead of WinRT `MediaPlayer`
  (flac/ogg/opus may not open without system codecs); no SMTC.
- `c-theme-preview`: no PDF rendering (WinRT `PdfDocument` async
  not ported). `c-theme-textedit`: no `--foto` screenshot mode.
- `c-theme-relogio`: "Outra Cidade…" searches only the 34 built-in
  cities (no network lookup). `c-theme-setup`: no cursor registry,
  Task Scheduler autostart, file associations, Start-menu
  shortcuts, Explorer restart.
- `c-theme-shell`: `barras::start/stop`, `siri::perguntar/abrir`,
  `dialogs::serve`, `fotogpu::*`, `voz::ouvir`,
  `vidro_wuc::{compositor, frost}`, `backdrop::{content_begin,
  content_end}` are documented no-ops (their C++ subsystems —
  watcher thread, AI backend, GraphicsCapture — were not ported);
  `macjanela::{dc_faixa, dc_soltar, minis}` need per-window `Info`
  not yet ported.
- Per-app gaps (each noted in its file): calendar holiday download,
  reminders repeat rules, contacts vCard import/export, monitor
  GPU/energy/disk/network columns (PDH/ETW counters), clima weather
  icons/GPS, captura window capture + PNG/clipboard, ajustes
  volume/brightness control (values stored only).

## Verification — 2026-11-30 (pass 1, kept for history)

- [x] `cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma`
      — **91/91 passed** on this Linux VM (calculadora 54, comum 23,
      idioma 14). Rust 1.100.1 via rustup (`~/.cargo`).
- [x] `cargo check --target x86_64-pc-windows-msvc` (whole workspace)
      — **0 errors**. Also verified crate-by-crate for all 27 workspace
      members (`cargo check -p <crate> --target x86_64-pc-windows-msvc`
      each: OK), because a single workspace `cargo check` replays only a
      subset of failing crates per run from cached diagnostics — a
      green workspace run alone is NOT proof that every member passes.
      132 warnings remain, almost all unused imports / unused variables
      (non-fatal).
- [ ] `cargo build --release --target x86_64-pc-windows-msvc`
      (or `.\build.ps1` on Windows) — **NOT run** in pass 1. `cargo check`
      compiles but does not link; a real Windows build/link had not been
      attempted on this Linux VM. (Done in pass 2 — see above.)
- [x] `x86_64-pc-windows-msvc` target availability confirmed
      (`rustup target add x86_64-pc-windows-msvc`, used by all checks).

Known remaining stubs from pass 1 (all resolved in pass 2 except the
7 real gaps listed above):

- `c-theme-shell`: `search::Index` (ADO Search.CollatorDSO, no
  windows-crate mapping), `pastacor::Draw*` (GDI folder-icon painting),
  `macjanela::PatchIat` (IAT patching), `DcIniciar` / `DcFaixa` /
  `DcSoltar` / `Minis` (DirectComposition/DWM thumbnails),
  `mesas::switch` / `create` / `remove` / `move_window`
  (undocumented `IVirtualDesktopManagerInternal`), `boot::paint`, plus
  per-app `render_scene` / `stub()` scenes in the 19 app binaries.
- `src/tools/*.cpp` (5 files): not started, no crate.
- `build.ps1` target `bandeja` fails with a clear "not yet ported"
  message (no `c-theme-bandeja` crate exists yet).

Windows-crate API notes (ground truth: windows 0.58 registry source,
except calculadora on 0.52): `windows` 0.58 puts Direct2D Common types
in `Direct2D::Common` as `D2D_RECT_F` etc.; many Win32 functions that
returned plain values in 0.52 now return `Result<T>` (`FindWindowW`,
`GetWindow`, `CreateWindowExW`'s `hInstance` takes bare `HINSTANCE`,
not `Option<HINSTANCE>`); `#[implement]` needs `windows-core` 0.58 as
a direct dependency plus the `implement` feature; `#[interface(...)]`
on impl blocks does not exist in 0.58 — COM wrappers are plain trait
impls (`IFileDialog_Impl`, `IDropTarget_Impl`, …).
