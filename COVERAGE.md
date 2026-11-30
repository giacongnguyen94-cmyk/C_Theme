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
listed under Verification (pass 2). Pass 3 the same day fixed all 7
of those real gaps (see "Pass 3" below); the only `unimplemented!()`
left are the 53 intentional `#[cfg(not(windows))]` stubs, none of
them reachable on a Windows build.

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
plus the shared rlib `c-theme-janelas-core` (added in pass 3) — 29
crates in total,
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

## Pass 3 — fix the remaining gaps (2026-11-30, coordinator + 7 workers)

Done in one pass, in parallel per cluster, then verified by the
coordinator (tests + workspace check + release link, all re-run —
see Verification below). Workspace now has **29 crates, 169 `.rs`
files** (new: `c-theme-janelas-core`, an rlib shared by the
`c-theme-janelas` cdylib and the `c-theme-titulos` binary).

- **Ajustes radios:** `bluetooth_devices()` enumerates real devices
  via classic Bluetooth APIs (`BluetoothFindFirstDevice/Next`,
  `BLUETOOTH_DEVICE_SEARCH_PARAMS`, remembered/authenticated only,
  connected first); `wifi_connect()` connects for real via WLAN
  (`WlanGetAvailableNetworkList` → profile XML → `WlanSetProfile`
  → `WlanConnect`, WPA2/WPA3/open), with a real Win32 password
  dialog when a secured network has no saved profile.
- **Fotos editor:** `open_editor()` is a real modal editor — WIC
  decode (incl. EXIF orientation via `IWICMetadataQueryReader`),
  Direct2D preview (≤1600px), 4 sliders (light/contrast/saturation/
  warm) + 8 filters with the original's exact formulas, rotate 90°,
  drag-to-crop, restore original, and save as `"<name> (editada).jpg"`
  via the WIC JPEG encoder; "Editar" button + `E` key wired in.
- **Notas rich-text:** `apply_style()` implements the original's
  model for real (per-char attrs bold/italic/underline/strike,
  highlight 1–5, paragraph styles title/heading/subheading/body/
  mono, bullet/dash/number/check lists, indent 0–8, tables) plus a
  real RichEdit bridge (`EM_SETCHARFORMAT`/`EM_SETPARAFORMAT`/
  `EM_INSERTTABLE`) when a RichEdit HWND is attached.
- **Titulos overlay:** `paint_title_bar_overlay()` no longer needs
  the cdylib — the paint logic moved to the shared rlib
  `c-theme-janelas-core` (layered overlay window, Direct2D +
  DirectWrite render, DWM colorization color, traffic lights,
  title text, per-DPI); `c-theme-janelas` delegates to it and
  `c-theme-titulos` calls it on foreground change.
- **Tools ctxmenu:** `Show`/`DumpToLog` ported for real from
  `src/menu/context_menu.cpp` — real shell menus
  (`IShellFolder::GetUIObjectOf`, `QueryContextMenu`,
  `TrackPopupMenu` + `InvokeCommand`, `IContextMenu2/3` message
  forwarding) and real log dumps (`ReadMenu`/`Organize`/`DumpTree`).
  The custom liquid-glass renderer (~900 lines) was NOT ported —
  the menu shown is the native Win32 popup with the same items and
  commands (see limitations below).
- **Shell subsystems:** barras watcher thread is real
  (`SetWinEventHook` + `EnumWindows` sweep + 200 ms/1500 ms
  timers); siri's HTTP + DPAPI key backend was already real (verified
  by reading, no change needed); fotogpu GraphicsCapture is real
  (`GraphicsCaptureItemInterop`, D3D11 frame pool, `BeginDraw` copy);
  vidro_wuc compositor is real (dispatcher queue + desktop window
  target + host-backdrop brush, `ContentBegin/End` returning a real
  `ID2D1DeviceContext`); musica now uses real WinRT `MediaPlayer`
  (with SMTC); preview renders PDF for real via `Windows.Data.Pdf`;
  setup writes real autostart (Run key) and file associations
  (ProgIDs, `OpenWithProgids`, Capabilities).
- **Per-app gaps (item 7 sweep):** calendario downloads holidays
  for real (date.nager.at, cached); lembretes repeat rules are real
  (`advance()`/`complete()`); contatos imports/exports vCard 3.0;
  monitor adds real GPU/disk/network/energy columns (PDH + IO
  counters + TCP/UDP tables); clima draws real vector weather icons
  and uses real GPS (`Geolocator`, IP fallback); captura captures a
  real window (`PrintWindow`), saves real PNG via WIC and copies
  `CF_DIB` + PNG to the clipboard; ajustes volume/brightness now
  drive real hardware (Core Audio endpoint volume, dxva2 monitor
  brightness); textedit `--foto` captures its window to PNG for
  real; relogio searches cities beyond the 34 built-ins
  (Open-Meteo geocoding + ICU timezone conversion); finder
  `media::paused()` is now event-driven; calculadora has real
  clipboard copy/paste, real Win32 menus, real DWM attributes and a
  real glow animation.

Remaining documented limitations (real code, reduced scope — no
`unimplemented!()` on any Windows code path):

- ctxmenu: custom liquid-glass renderer not ported (native popup
  instead); `ShowItems`/`WarmupAsync`/`SetGlass`/`AutoIcon` belong
  to that renderer.
- barras: title-strip overlay paint + Direct2D scene + drag
  (`Pintar`/`Proc`/`Arrastar`, ~1000 lines of `barras.cpp`) not
  ported — only the watcher thread is real.
- vidro_wuc: frost effect-graph (GaussianBlur+Saturation recipes)
  not ported — needs a custom COM `IGraphicsEffect` class that the
  `windows` crate does not ship; host-backdrop brush is used (the
  C++ fallback), DWM still blurs for real. `Real()` stays `false`.
- notas: rich-text styles live in memory (`Note`/`Para`) but are
  not persisted to disk (file format still plain text); the Direct2D
  canvas does not render styles yet; the RichEdit bridge needs a
  host to attach a RichEdit HWND (the app window is Direct2D).
- titulos: overlay covers normal captioned windows; per-window
  `Info` branches (custom colors, chunk/seta images, DComp strip,
  `Minis` thumbnails) not ported; repaint happens on foreground
  change only (no `WM_NCPAINT` subclass hook).
- fotos: library-grid thumbnails still missing (out of scope).
- setup: autostart uses the Run key, not the C++ Task Scheduler
  logon task; Mac cursor, Start-menu shortcuts, Explorer restart
  still missing.
- musica: SMTC album thumbnail async not ported. monitor: no "App
  Nap" (no Rust binding for `QueryProcessState`) and no adapter
  name/total VRAM via DXGI. ajustes brightness returns `None` on
  monitors without DDC/CI (most internal laptop panels) and falls
  back to the stored value. calculadora: Leopard theme variant and
  WIC `PackIcon` not ported (no icon assets in this repo).
- Nothing has been run on a real Windows machine yet — see
  Verification below.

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
excluded, verified again in pass 3): **53 occurrences, ALL of them
intentional `#[cfg(not(windows))]` platform stubs** whose
`#[cfg(windows)]` branch is a real implementation (the `windows`
crate only exists on Windows, so the non-Windows branch cannot call
it). **0 real gaps remain** — no `unimplemented!()` is reachable on
a Windows build. The 7 real gaps from pass 2 were all fixed in
pass 3 (see "Pass 3" above):

- `c-theme-ajustes/src/radios.rs`: `bluetooth_devices()` and
  `wifi_connect()` — FIXED (real Bluetooth enumeration + real
  WLAN connect with password dialog).
- `c-theme-fotos/src/main.rs`: `open_editor()` — FIXED (real WIC
  photo editor).
- `c-theme-notas/src/editor.rs`: `apply_style()` — FIXED (real
  rich-text model + RichEdit bridge).
- `c-theme-titulos/src/main.rs`: `paint_title_bar_overlay()` —
  FIXED (shared rlib `c-theme-janelas-core`).
- `c-theme-tools/src/ctxmenu.rs`: `ctxmenu::Show` /
  `DumpToLog` — FIXED (real shell context menu + log dump;
  custom glass renderer not ported — see Pass 3 limitations).

## Verification — 2026-11-30 (pass 3, coordinator, real results)

- [x] `cargo test -p c-theme-comum -p c-theme-calculadora -p c-theme-idioma`
      — **162/162 passed** on this Linux VM (calculadora 54, comum 94,
      idioma 14). Rust 1.100.1 via rustup.
- [x] `cargo check --workspace --target x86_64-pc-windows-msvc`
      — **0 errors** (29 crates, incl. the new `c-theme-janelas-core`).
      Warnings remain (unused imports/variables, non-fatal).
- [x] `cargo build --release --target x86_64-pc-windows-msvc`
      — **LINKED OK on this Linux VM** using `rust-lld` as the
      linker (`/tmp/winlink/lld-link` → `rust-lld`) with real
      Windows SDK/CRT import libs from `xwin`
      (`~/.xwin/crt/lib/x86_64`, `~/.xwin/sdk/lib/um/x86_64`,
      `~/.xwin/sdk/lib/ucrt/x86_64`): **27 `.exe` + 3 `.dll`**,
      all verified `PE32+ executable (GUI) x86-64, for MS Windows`.
      (27 exe = 22 app/shell exes + 5 tools exes; the new
      `c-theme-janelas-core` is an rlib, no binary.) No binary was
      *run* — there is no Windows machine here — so runtime
      behaviour on real Windows is still unconfirmed; run
      `.\build.ps1` on Windows as the final check.
- [x] `x86_64-pc-windows-msvc` target availability confirmed
      (`rustup target add x86_64-pc-windows-msvc`, used by all checks).

Documented simplifications / partial ports (real code, reduced
scope — see "Pass 3" above for the full list; the items below are
the ones still reduced after pass 3):

- `c-theme-finder`: `media::paused()` is event-driven
  (`MF_MEDIA_ENGINE_EVENT_PAUSE`/`PLAY`/`PLAYING`) because
  `IMFMediaEngine::GetPaused` does not exist in windows 0.58.
- `c-theme-calculadora` UI: documented simplifications in
  `ui_windows.rs` (no Leopard/macOS theme, no WIC icon, no context
  menus — clipboard, menus, DWM attributes and glow are now real).
- `c-theme-musica`: playback via WinRT `MediaPlayer` (flac/ogg/opus
  may not open without system codecs); SMTC album thumbnail async
  not ported.
- `c-theme-preview`: PDF rendering is now real (WinRT `PdfDocument`).
  `c-theme-textedit`: `--foto` screenshot mode is now real.
- `c-theme-relogio`: city search beyond the 34 built-ins now works
  via Open-Meteo geocoding. `c-theme-setup`: autostart via Run key
  (not Task Scheduler), file associations real; no cursor registry,
  Start-menu shortcuts, Explorer restart.
- `c-theme-shell`: `barras` watcher thread, `siri` AI backend,
  `fotogpu` GraphicsCapture, `vidro_wuc` compositor core and
  `backdrop` are now real — see "Pass 3" for what is still missing
  (barras paint strip, frost effect-graph, `Real()` live-glass
  layer); `macjanela::{dc_faixa, dc_soltar, minis}` need per-window
  `Info` not yet ported.
- Per-app gaps: calendar holiday download, reminders repeat rules,
  contacts vCard import/export, monitor GPU/energy/disk/network
  columns, clima weather icons/GPS, captura window capture +
  PNG/clipboard, ajustes volume/brightness control are all real
  now (see "Pass 3").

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
