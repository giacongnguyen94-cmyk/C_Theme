// c-theme-musica — music library player (macOS Music-like).
//
// Port of `src/musica/main.cpp` (647 lines), golden layout: sidebar
// (Biblioteca: Recentes / Artistas / Álbuns / Músicas), top bar with the
// view title + search field + sort menu, song rows / artist list / album
// grid, and a floating player capsule (shuffle / prev / play / next /
// repeat, album art, title / artist, scrub bar, volume). The library is
// scanned for real from the user's Music folder (mp3/m4a/flac/wav/aac/ogg/
// wma/aif/aiff/opus) with real metadata from `IPropertyStore`
// (title / artist / album / duration / track) and real album art from
// `IShellItemImageFactory`.
//
// Playback is the real WinRT `Windows.Media.Playback` `MediaPlayer`
// (as in the C++ original): `MediaSource::CreateFromUri` +
// `MediaPlaybackItem` with music display properties, `Play`/`Pause`,
// `PlaybackSession` position/duration/seek, `Volume`, `MediaEnded` and
// the SMTC command manager (next/prev) posting back to the window.
// `MediaPlayer` plays every format the system Media Foundation pipeline
// supports (mp3, m4a, flac, wav, aac, ogg, wma, opus), unlike MCI.

#![windows_subsystem = "windows"]
#![allow(non_snake_case)]

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::os::windows::fs::MetadataExt;
use std::sync::{Mutex, OnceLock};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{
    MediaPlaybackCommandManagerNextReceivedEventArgs,
    MediaPlaybackCommandManagerPreviousReceivedEventArgs, MediaPlaybackItem, MediaPlaybackState,
    MediaPlayer,
};
use windows::Media::MediaPlaybackType;
use windows::Win32::Foundation::{BOOL, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, IBindCtx, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Variant::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SB: f32 = 200.0;
const TB: f32 = 52.0;
const ROWH: f32 = 28.0;
const WM_SCAN: u32 = WM_APP + 3;
const WM_ART: u32 = WM_APP + 4;
/// Posted by the `MediaPlayer.MediaEnded` handler (replaces MCI's
/// `MM_MCINOTIFY`).
const WM_ENDED: u32 = WM_APP + 5;
/// Posted by the SMTC command-manager Next/Previous handlers.
const WM_SMTC_NEXT: u32 = WM_APP + 6;
const WM_SMTC_PREV: u32 = WM_APP + 7;
const COPYDATA_MUSICA: usize = 0x4D555343;

#[derive(Clone)]
struct Song {
    path: String,
    title: String,
    artist: String,
    album: String,
    track: i32,
    secs: f64,
    added: u64,
}

#[derive(Clone, Copy)]
struct Hit {
    kind: i32,
    arg: i32,
    r: D2D_RECT_F,
}

struct ArtData {
    album: String,
    w: u32,
    h: u32,
    px: Vec<u8>,
}

struct State {
    rt: Option<ID2D1HwndRenderTarget>,
    dw: Option<IDWriteFactory>,
    tf_side: Option<IDWriteTextFormat>,
    tf_head: Option<IDWriteTextFormat>,
    tf_row: Option<IDWriteTextFormat>,
    tf_row_r: Option<IDWriteTextFormat>,
    tf_small: Option<IDWriteTextFormat>,
    tf_lcd: Option<IDWriteTextFormat>,
    tf_lcd_sub: Option<IDWriteTextFormat>,
    tf_icon: Option<IDWriteTextFormat>,
    tf_icon_big: Option<IDWriteTextFormat>,
    tf_sec: Option<IDWriteTextFormat>,
    tf_side_b: Option<IDWriteTextFormat>,
    tf_title_g: Option<IDWriteTextFormat>,
    tf_icon_s: Option<IDWriteTextFormat>,
    tf_lcd_l: Option<IDWriteTextFormat>,
    tf_lcd_sub_l: Option<IDWriteTextFormat>,
    songs: Vec<Song>,
    rows: Vec<usize>,
    queue: Vec<usize>,
    pos: i32,
    view: i32,
    artist_sel: String,
    album_sel: String,
    scroll: f32,
    sel_row: i32,
    shuffle: bool,
    repeat: i32,
    volume: f32,
    search: String,
    sort_by: i32,
    scanning: bool,
    art: HashMap<String, Option<ID2D1Bitmap>>,
    art_asked: HashSet<String>,
    hits: Vec<Hit>,
    playing: bool,
    player_open: bool,
    /// The WinRT `MediaPlayer` (created lazily by `ensure_player`).
    player: Option<MediaPlayer>,
    pos_ms: u64,
    len_ms: u64,
    hwnd_raw: isize,
    search_edit: Option<HWND>,
    search_brush: Option<HBRUSH>,
    search_font: Option<HFONT>,
}

impl State {
    fn new() -> Self {
        State {
            rt: None,
            dw: None,
            tf_side: None,
            tf_head: None,
            tf_row: None,
            tf_row_r: None,
            tf_small: None,
            tf_lcd: None,
            tf_lcd_sub: None,
            tf_icon: None,
            tf_icon_big: None,
            tf_sec: None,
            tf_side_b: None,
            tf_title_g: None,
            tf_icon_s: None,
            tf_lcd_l: None,
            tf_lcd_sub_l: None,
            songs: Vec::new(),
            rows: Vec::new(),
            queue: Vec::new(),
            pos: -1,
            view: 3,
            artist_sel: String::new(),
            album_sel: String::new(),
            scroll: 0.0,
            sel_row: -1,
            shuffle: false,
            repeat: 0,
            volume: 0.8,
            search: String::new(),
            sort_by: 0,
            scanning: true,
            art: HashMap::new(),
            art_asked: HashSet::new(),
            hits: Vec::new(),
            playing: false,
            player_open: false,
            player: None,
            pos_ms: 0,
            len_ms: 0,
            hwnd_raw: 0,
            search_edit: None,
            search_brush: None,
            search_font: None,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::new()))
}
/// All access happens on the single UI thread (COM/D2D objects are not Send).
unsafe impl Send for State {}
unsafe impl Sync for State {}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x0, top: y0, right: x1, bottom: y1 }
}
fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}
fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
fn w16z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn rgb(r: u32, g: u32, b: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}
fn colorf(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}
fn dark_mode() -> bool {
    unsafe {
        let mut data = 1u32;
        let mut len = 4u32;
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut len),
        );
        r.0 == 0 && data == 0
    }
}
fn scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 }
}
fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    let s = scale(hwnd);
    (r.right as f32 / s, r.bottom as f32 / s)
}
fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}
fn mmss(s: f64) -> String {
    let t = s as i64;
    format!("{}:{:02}", t / 60, t % 60)
}
fn lo(s: &str) -> String {
    s.to_lowercase()
}
fn matches(q: &str, a: &str) -> bool {
    q.is_empty() || lo(a).contains(&lo(q))
}

// ---------- WinRT MediaPlayer playback engine ----------
//
// Mirrors the C++ (`src/musica/main.cpp`): one global `MediaPlayer`,
// `MediaPlaybackItem` per song with music display properties, SMTC
// command manager, `MediaEnded` → `WM_ENDED`.

fn player() -> Option<MediaPlayer> {
    state().lock().unwrap().player.clone()
}

/// Create the player on first use (volume + `MediaEnded` + SMTC
/// next/prev, all posting back to `hwnd`), or return the existing one.
fn ensure_player(hwnd: HWND) -> Option<MediaPlayer> {
    if let Some(p) = player() {
        return Some(p);
    }
    let p = MediaPlayer::new().ok()?;
    let vol = state().lock().unwrap().volume as f64;
    let _ = p.SetVolume(vol);
    // `HWND` wraps `*mut c_void` and is not `Send`; WinRT event
    // handlers must be `Send`, so capture the raw value instead.
    let h = hwnd.0 as isize;
    let _ = p.MediaEnded(&TypedEventHandler::new(move |_, _| {
        unsafe {
            let _ = PostMessageW(HWND(h as *mut core::ffi::c_void), WM_ENDED, WPARAM(0), LPARAM(0));
        }
        Ok(())
    }));
    if let Ok(cm) = p.CommandManager() {
        if let Ok(b) = cm.NextBehavior() {
            let _ = b.SetEnablingRule(windows::Media::Playback::MediaCommandEnablingRule::Always);
        }
        if let Ok(b) = cm.PreviousBehavior() {
            let _ = b.SetEnablingRule(windows::Media::Playback::MediaCommandEnablingRule::Always);
        }
        let h = hwnd.0 as isize;
        let _ = cm.NextReceived(&TypedEventHandler::new(
            move |_: &Option<windows::Media::Playback::MediaPlaybackCommandManager>, a: &Option<MediaPlaybackCommandManagerNextReceivedEventArgs>| {
            if let Some(a) = a {
                let _ = a.SetHandled(true);
            }
            unsafe {
                let _ = PostMessageW(HWND(h as *mut core::ffi::c_void), WM_SMTC_NEXT, WPARAM(0), LPARAM(0));
            }
            Ok(())
        }));
        let h = hwnd.0 as isize;
        let _ = cm.PreviousReceived(&TypedEventHandler::new(
            move |_: &Option<windows::Media::Playback::MediaPlaybackCommandManager>, a: &Option<MediaPlaybackCommandManagerPreviousReceivedEventArgs>| {
            if let Some(a) = a {
                let _ = a.SetHandled(true);
            }
            unsafe {
                let _ = PostMessageW(HWND(h as *mut core::ffi::c_void), WM_SMTC_PREV, WPARAM(0), LPARAM(0));
            }
            Ok(())
        }));
    }
    state().lock().unwrap().player = Some(p.clone());
    Some(p)
}

fn player_close() {
    if let Some(p) = player() {
        let _ = p.Pause();
        // Detach the source so the pipeline releases the file.
        let _ = p.SetSource(None);
    }
    let mut st = state().lock().unwrap();
    st.player_open = false;
    st.playing = false;
}

fn player_set_volume() {
    if let Some(p) = player() {
        let v = state().lock().unwrap().volume as f64;
        let _ = p.SetVolume(v.clamp(0.0, 1.0));
    }
}

/// Current position in ms (0 when nothing is loaded).
fn player_pos_ms() -> u64 {
    let Some(p) = player() else { return 0 };
    let Ok(s) = p.PlaybackSession() else { return 0 };
    let Ok(t) = s.Position() else { return 0 };
    (t.Duration.max(0) / 10_000) as u64
}

/// Natural duration in ms (0 when unknown).
fn player_len_ms() -> u64 {
    let Some(p) = player() else { return 0 };
    let Ok(s) = p.PlaybackSession() else { return 0 };
    let Ok(t) = s.NaturalDuration() else { return 0 };
    (t.Duration.max(0) / 10_000) as u64
}

fn player_playing() -> bool {
    let Some(p) = player() else { return false };
    p.PlaybackSession()
        .map(|s| s.PlaybackState().map(|st| st == MediaPlaybackState::Playing).unwrap_or(false))
        .unwrap_or(false)
}

fn player_seek(ms: u64) {
    if let Some(p) = player() {
        if let Ok(s) = p.PlaybackSession() {
            let _ = s.SetPosition(TimeSpan { Duration: (ms as i64).saturating_mul(10_000) });
        }
    }
}

/// `Item(s)` from the C++: a `MediaPlaybackItem` with the music display
/// properties (title / artist / album) for the SMTC / Now Playing UI.
fn playback_item(s: &Song) -> Option<MediaPlaybackItem> {
    let uri = format!("file:///{}", s.path.replace('\\', "/"));
    let uri = Uri::CreateUri(&HSTRING::from(uri)).ok()?;
    let src = MediaSource::CreateFromUri(&uri).ok()?;
    let item = MediaPlaybackItem::Create(&src).ok()?;
    if let Ok(dp) = item.GetDisplayProperties() {
        let _ = dp.SetType(MediaPlaybackType::Music);
        if let Ok(mp) = dp.MusicProperties() {
            let _ = mp.SetTitle(&HSTRING::from(&s.title));
            let _ = mp.SetArtist(&HSTRING::from(&s.artist));
            let _ = mp.SetAlbumTitle(&HSTRING::from(&s.album));
        }
        let _ = item.ApplyDisplayProperties(&dp);
    }
    Some(item)
}

fn play_index(hwnd: HWND, pos: i32) {
    let (song, title, artist) = {
        let st = state().lock().unwrap();
        if pos < 0 || pos as usize >= st.queue.len() {
            return;
        }
        let s = st.songs[st.queue[pos as usize]].clone();
        (s.clone(), s.title.clone(), s.artist.clone())
    };
    if ensure_player(hwnd).is_none() {
        return;
    }
    let Some(item) = playback_item(&song) else { return };
    player_close();
    // `player_close` only detaches the source; the player object stays.
    let Some(p) = player() else { return };
    // `MediaPlayer.Source` is an `IMediaPlaybackSource`; cast the item.
    let src = match windows::core::Interface::cast::<windows::Media::Playback::IMediaPlaybackSource>(&item) {
        Ok(s) => s,
        Err(_) => return,
    };
    if p.SetSource(Some(&src)).is_err() {
        return;
    }
    {
        let mut st = state().lock().unwrap();
        st.player_open = true;
        st.pos = pos;
        st.pos_ms = 0;
        st.len_ms = 0;
    }
    player_set_volume();
    if p.Play().is_err() {
        return;
    }
    {
        let mut st = state().lock().unwrap();
        st.playing = true;
        st.len_ms = player_len_ms();
    }
    let t = w16z(&format!("{} — {}", title, artist));
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(t.as_ptr()));
    }
    invalidate(hwnd);
}

fn toggle_play(hwnd: HWND) {
    let (pos, rows_empty, sel) = {
        let st = state().lock().unwrap();
        (st.pos, st.rows.is_empty(), st.sel_row)
    };
    if pos < 0 {
        if !rows_empty {
            let list = state().lock().unwrap().rows.clone();
            play_from(hwnd, &list, sel.max(0) as usize);
        }
        return;
    }
    if player_playing() {
        if let Some(p) = player() {
            let _ = p.Pause();
        }
        state().lock().unwrap().playing = false;
    } else {
        if let Some(p) = ensure_player(hwnd) {
            let _ = p.Play();
            state().lock().unwrap().playing = true;
        }
    }
    invalidate(hwnd);
}

fn next_track(hwnd: HWND, d: i32) {
    let (queue_len, pos, repeat) = {
        let st = state().lock().unwrap();
        (st.queue.len(), st.pos, st.repeat)
    };
    if queue_len == 0 {
        return;
    }
    let mut p = pos + d;
    if p as usize >= queue_len {
        if repeat == 1 {
            p = 0;
        } else {
            if let Some(pl) = player() {
                let _ = pl.Pause();
            }
            state().lock().unwrap().playing = false;
            invalidate(hwnd);
            return;
        }
    }
    if p < 0 {
        p = 0;
    }
    play_index(hwnd, p);
}

fn play_from(hwnd: HWND, list: &[usize], start: usize) {
    if list.is_empty() {
        return;
    }
    let mut q: Vec<usize> = list.to_vec();
    let mut start = start.min(q.len() - 1);
    if state().lock().unwrap().shuffle {
        let first = q[start];
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut h = DefaultHasher::new();
        std::time::SystemTime::now().hash(&mut h);
        let mut seed = h.finish();
        let mut rnd = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        for i in (1..q.len()).rev() {
            let j = rnd() % (i + 1);
            q.swap(i, j);
        }
        if let Some(it) = q.iter().position(|&x| x == first) {
            q.swap(0, it);
        }
        start = 0;
    }
    state().lock().unwrap().queue = q;
    play_index(hwnd, start as i32);
}

// ---------- metadata / scan / art ----------

fn prop_str(ps: &IPropertyStore, key: &PROPERTYKEY) -> String {
    unsafe {
        let mut pv = match ps.GetValue(key) {
            Ok(v) => v,
            Err(_) => return String::new(),
        };
        let mut out = String::new();
        let vt = pv.as_raw().Anonymous.Anonymous.vt;
        if vt == VT_LPWSTR.0 {
            let p = pv.as_raw().Anonymous.Anonymous.Anonymous.pwszVal;
            if !p.is_null() {
                let mut len = 0;
                while *p.add(len) != 0 {
                    len += 1;
                }
                out = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            }
        } else if vt == (VT_VECTOR.0 | VT_LPWSTR.0) {
            let cal = pv.as_raw().Anonymous.Anonymous.Anonymous.calpwstr;
            if cal.cElems > 0 && !cal.pElems.is_null() {
                let p = *cal.pElems;
                if !p.is_null() {
                    let mut len = 0;
                    while *p.add(len) != 0 {
                        len += 1;
                    }
                    out = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                }
            }
        }
        let _ = PropVariantClear(&mut pv as *mut _);
        out
    }
}

fn read_song(path: &str) -> Song {
    let mut s = Song {
        path: path.to_string(),
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        track: 0,
        secs: 0.0,
        added: 0,
    };
    if let Ok(md) = std::fs::metadata(path) {
        if let Ok(t) = md.created() {
            s.added = t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        }
    }
    unsafe {
        let p_w = w16z(path);
        if let Ok(ps) = SHGetPropertyStoreFromParsingName::<PCWSTR, Option<&IBindCtx>, IPropertyStore>(PCWSTR(p_w.as_ptr()), None, GPS_DEFAULT) {
            s.title = prop_str(&ps, &PKEY_Title);
            s.artist = prop_str(&ps, &PKEY_Music_Artist);
            if s.artist.is_empty() {
                s.artist = prop_str(&ps, &PKEY_Music_AlbumArtist);
            }
            s.album = prop_str(&ps, &PKEY_Music_AlbumTitle);
            if let Ok(mut pv) = ps.GetValue(&PKEY_Media_Duration) {
                if pv.as_raw().Anonymous.Anonymous.vt == VT_UI8.0 {
                    s.secs = pv.as_raw().Anonymous.Anonymous.Anonymous.uhVal as f64 / 1e7;
                }
                let _ = PropVariantClear(&mut pv as *mut _);
            }
            if let Ok(mut pv) = ps.GetValue(&PKEY_Music_TrackNumber) {
                if pv.as_raw().Anonymous.Anonymous.vt == VT_UI4.0 {
                    s.track = pv.as_raw().Anonymous.Anonymous.Anonymous.ulVal as i32;
                }
                let _ = PropVariantClear(&mut pv as *mut _);
            }
        }
    }
    if s.title.is_empty() {
        let base = std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string());
        s.title = base.rsplit_once('.').map(|(b, _)| b.to_string()).unwrap_or(base);
    }
    if s.artist.is_empty() {
        s.artist = "Artista Desconhecido".to_string();
    }
    if s.album.is_empty() {
        s.album = "Álbum Desconhecido".to_string();
    }
    s
}

const EXTS: [&str; 10] = ["mp3", "m4a", "flac", "wav", "aac", "ogg", "wma", "aif", "aiff", "opus"];

fn scan_dir(dir: &std::path::Path, out: &mut Vec<Song>) {
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for e in rd.flatten() {
        let p = e.path();
        let md = match e.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let attrs = md.file_attributes();
        if attrs & 0x2 != 0 || attrs & 0x4 != 0 {
            continue; // hidden / system
        }
        if md.is_dir() {
            scan_dir(&p, out);
        } else if md.is_file() {
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if EXTS.contains(&ext.as_str()) {
                out.push(read_song(&p.to_string_lossy()));
            }
        }
    }
}

fn start_scan(hwnd: HWND) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut root = String::new();
        unsafe {
            if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Music, KNOWN_FOLDER_FLAG(0), None) {
                let mut len = 0;
                while *p.0.add(len) != 0 {
                    len += 1;
                }
                root = String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len));
                CoTaskMemFree(Some(p.0 as *const c_void));
            }
        }
        let mut v: Vec<Song> = Vec::new();
        if !root.is_empty() {
            scan_dir(std::path::Path::new(&root), &mut v);
        }
        v.sort_by(|a, b| lo(&a.title).cmp(&lo(&b.title)));
        let raw = Box::into_raw(Box::new(v));
        let hwnd2 = HWND(hwnd_raw as *mut c_void);
        unsafe {
            if PostMessageW(hwnd2, WM_SCAN, WPARAM(0), LPARAM(raw as isize)).is_err() {
                let _ = Box::from_raw(raw);
            }
        }
    });
}

fn ask_art(hwnd: HWND, album: &str, file: &str) {
    {
        let mut st = state().lock().unwrap();
        if st.art_asked.contains(album) {
            return;
        }
        st.art_asked.insert(album.to_string());
    }
    let album = album.to_string();
    let file = file.to_string();
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut d = ArtData { album: album.clone(), w: 0, h: 0, px: Vec::new() };
        unsafe {
            let f_w = w16z(&file);
            if let Ok(f) = SHCreateItemFromParsingName::<PCWSTR, Option<&IBindCtx>, IShellItemImageFactory>(PCWSTR(f_w.as_ptr()), None) {
                if let Ok(hb) = f.GetImage(SIZE { cx: 300, cy: 300 }, SIIGBF_THUMBNAILONLY) {
                    let mut bm = BITMAP::default();
                    if GetObjectW(hb, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut c_void)) != 0 {
                        let w = bm.bmWidth as u32;
                        let h = bm.bmHeight.unsigned_abs();
                        d.w = w;
                        d.h = h;
                        d.px.resize((w as usize) * (h as usize) * 4, 0);
                        let mut bi = BITMAPINFO::default();
                        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                        bi.bmiHeader.biWidth = w as i32;
                        bi.bmiHeader.biHeight = -(h as i32);
                        bi.bmiHeader.biPlanes = 1;
                        bi.bmiHeader.biBitCount = 32;
                        bi.bmiHeader.biCompression = BI_RGB.0;
                        let dc = GetDC(None);
                        let _ = GetDIBits(dc, hb, 0, h, Some(d.px.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
                        let _ = ReleaseDC(None, dc);
                        for i in (3..d.px.len()).step_by(4) {
                            d.px[i] = 255;
                        }
                    }
                    let _ = DeleteObject(hb);
                }
            }
        }
        let boxed = Box::new(d);
        let hwnd2 = HWND(hwnd_raw as *mut c_void);
        unsafe {
            let _ = PostMessageW(hwnd2, WM_ART, WPARAM(0), LPARAM(Box::into_raw(boxed) as isize));
        }
    });
}

fn art_for(hwnd: HWND, s: &Song) -> Option<ID2D1Bitmap> {
    let st = state().lock().unwrap();
    if let Some(b) = st.art.get(&s.album) {
        return b.clone();
    }
    drop(st);
    ask_art(hwnd, &s.album, &s.path);
    None
}

// ---------- rows / views ----------

fn albums() -> Vec<String> {
    let st = state().lock().unwrap();
    let mut seen: HashSet<String> = HashSet::new();
    let mut v: Vec<String> = Vec::new();
    for s in &st.songs {
        if !seen.contains(&s.album)
            && (st.artist_sel.is_empty() || s.artist == st.artist_sel)
            && (matches(&st.search, &s.album) || matches(&st.search, &s.artist))
        {
            seen.insert(s.album.clone());
            v.push(s.album.clone());
        }
    }
    v.sort();
    v
}

fn artists() -> Vec<String> {
    let st = state().lock().unwrap();
    let mut seen: HashSet<String> = HashSet::new();
    let mut v: Vec<String> = Vec::new();
    for s in &st.songs {
        if !seen.contains(&s.artist) && matches(&st.search, &s.artist) {
            seen.insert(s.artist.clone());
            v.push(s.artist.clone());
        }
    }
    v.sort();
    v
}

fn build_rows() {
    let (view, artist_sel, album_sel, search, sort_by) = {
        let st = state().lock().unwrap();
        (st.view, st.artist_sel.clone(), st.album_sel.clone(), st.search.clone(), st.sort_by)
    };
    let songs = state().lock().unwrap().songs.clone();
    let mut rows: Vec<usize> = Vec::new();
    for (i, s) in songs.iter().enumerate() {
        if view == 1 && !artist_sel.is_empty() && s.artist != artist_sel {
            continue;
        }
        if view == 2 && !album_sel.is_empty() && s.album != album_sel {
            continue;
        }
        if !matches(&search, &s.title) && !matches(&search, &s.artist) && !matches(&search, &s.album) {
            continue;
        }
        rows.push(i);
    }
    if sort_by != 0 && (view == 3 || view == 0) {
        rows.sort_by(|&a, &b| {
            let x = &songs[a];
            let y = &songs[b];
            let p = if sort_by == 1 { &x.title } else if sort_by == 2 { &x.artist } else { &x.album };
            let q = if sort_by == 1 { &y.title } else if sort_by == 2 { &y.artist } else { &y.album };
            lo(p).cmp(&lo(q))
        });
    }
    if view == 0 {
        rows.sort_by(|&a, &b| songs[b].added.cmp(&songs[a].added));
    }
    if view == 2 && !album_sel.is_empty() {
        rows.sort_by(|&a, &b| songs[a].track.cmp(&songs[b].track));
    }
    if view == 0 && rows.len() > 100 {
        rows.truncate(100);
    }
    state().lock().unwrap().rows = rows;
}

fn play_file(hwnd: HWND, path: &str) {
    if path.is_empty() {
        return;
    }
    let idx = {
        let mut st = state().lock().unwrap();
        let mut idx = st.songs.iter().position(|s| s.path.eq_ignore_ascii_case(path));
        if idx.is_none() {
            st.songs.push(read_song(path));
            idx = Some(st.songs.len() - 1);
        }
        idx.unwrap()
    };
    let dir = std::path::Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let (q, start) = {
        let st = state().lock().unwrap();
        let mut q: Vec<usize> = Vec::new();
        for (i, s) in st.songs.iter().enumerate() {
            let d = std::path::Path::new(&s.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            if d.eq_ignore_ascii_case(&dir) {
                q.push(i);
            }
        }
        let start = q.iter().position(|&x| x == idx).unwrap_or(0);
        (q, start)
    };
    state().lock().unwrap().queue = q;
    play_index(hwnd, start as i32);
}

// ---------- fonts / paint ----------

fn has_font(dw: &IDWriteFactory, name: &str) -> bool {
    unsafe {
        let mut fc: Option<IDWriteFontCollection> = None;
        if dw.GetSystemFontCollection(&mut fc, false).is_err() {
            return false;
        }
        let fc = match fc {
            Some(f) => f,
            None => return false,
        };
        let w = w16z(name);
        let mut idx = 0u32;
        let mut exists = BOOL(0);
        fc.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool()
    }
}

fn icon_family(dw: &IDWriteFactory) -> &'static str {
    if has_font(dw, "Segoe MDL2 Assets") {
        "Segoe MDL2 Assets"
    } else {
        "Segoe UI Symbol"
    }
}

fn make_fmt(dw: &IDWriteFactory, fam: &str, size: f32, weight: DWRITE_FONT_WEIGHT, align: DWRITE_TEXT_ALIGNMENT) -> Option<IDWriteTextFormat> {
    let fam_w = w16z(fam);
    unsafe {
        let f = dw
            .CreateTextFormat(PCWSTR(fam_w.as_ptr()), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))
            .ok()?;
        let _ = f.SetTextAlignment(align);
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        Some(f)
    }
}

fn make_fonts() {
    let mut st = state().lock().unwrap();
    let dw = match st.dw.clone() {
        Some(d) => d,
        None => return,
    };
    let disp = if has_font(&dw, "SF Pro Display") { "SF Pro Display" } else { "Segoe UI" };
    let fam = if has_font(&dw, "SF Pro Text") { "SF Pro Text" } else { "Segoe UI" };
    let icon = icon_family(&dw);
    st.tf_side = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_head = make_fmt(&dw, disp, 26.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_row = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_row_r = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_small = make_fmt(&dw, fam, 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_lcd = make_fmt(&dw, fam, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_lcd_sub = make_fmt(&dw, fam, 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_icon = make_fmt(&dw, icon, 15.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_icon_big = make_fmt(&dw, icon, 24.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_sec = make_fmt(&dw, fam, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_side_b = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_title_g = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_icon_s = make_fmt(&dw, icon, 14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_lcd_l = make_fmt(&dw, fam, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_lcd_sub_l = make_fmt(&dw, fam, 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
}

fn ensure_rt(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    if st.rt.is_some() {
        return;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) as f32 };
    let (w, h) = {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
        }
        (r.right.max(1), r.bottom.max(1))
    };
    let factory = match unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) } {
        Ok(f) => f,
        Err(_) => return,
    };
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
        dpiX: dpi,
        dpiY: dpi,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
        hwnd,
        pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 },
        presentOptions: D2D1_PRESENT_OPTIONS_NONE,
    };
    if let Ok(rt) = unsafe { factory.CreateHwndRenderTarget(&props, &hprops) } {
        st.rt = Some(rt);
    }
}

fn search_field_rect(sw: f32) -> D2D_RECT_F {
    rect(sw - 8.0 - 141.0, 8.0, sw - 8.0, 44.0)
}

fn layout_search(hwnd: HWND) {
    let st = state().lock().unwrap();
    let edit = match st.search_edit {
        Some(e) => e,
        None => return,
    };
    let sc = scale(hwnd);
    let (sw, _) = client_size(hwnd);
    let f = search_field_rect(sw);
    drop(st);
    unsafe {
        let _ = SetWindowPos(
            edit,
            None,
            ((f.left + 30.0) * sc) as i32,
            ((f.top + 9.0) * sc) as i32,
            ((f.right - f.left - 40.0) * sc) as i32,
            ((f.bottom - f.top - 18.0) * sc) as i32,
            SWP_NOZORDER,
        );
    }
}

fn paint(hwnd: HWND) {
    ensure_rt(hwnd);
    let mut st = state().lock().unwrap();
    if st.dw.is_none() {
        if let Ok(dw) = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) } {
            st.dw = Some(dw);
            drop(st);
            make_fonts();
            st = state().lock().unwrap();
        } else {
            return;
        }
    }
    if st.tf_side.is_none() {
        drop(st);
        make_fonts();
        st = state().lock().unwrap();
    }
    let rt = match st.rt.clone() {
        Some(r) => r,
        None => return,
    };
    let (tf_side, tf_head, tf_row, tf_row_r, tf_small, tf_lcd, tf_lcd_sub, tf_icon, tf_icon_big, tf_sec, tf_side_b, tf_title_g, tf_icon_s, tf_lcd_l, tf_lcd_sub_l) = match (
        st.tf_side.clone(), st.tf_head.clone(), st.tf_row.clone(), st.tf_row_r.clone(), st.tf_small.clone(),
        st.tf_lcd.clone(), st.tf_lcd_sub.clone(), st.tf_icon.clone(), st.tf_icon_big.clone(), st.tf_sec.clone(),
        st.tf_side_b.clone(), st.tf_title_g.clone(), st.tf_icon_s.clone(), st.tf_lcd_l.clone(), st.tf_lcd_sub_l.clone(),
    ) {
        (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f), Some(g), Some(h), Some(i), Some(j), Some(k), Some(l), Some(m), Some(n), Some(o)) => (a, b, c, d, e, f, g, h, i, j, k, l, m, n, o),
        _ => return,
    };
    let dark = dark_mode();
    let (sw, sh) = client_size(hwnd);
    let view = st.view;
    let artist_sel = st.artist_sel.clone();
    let album_sel = st.album_sel.clone();
    let scroll = st.scroll;
    let sel_row = st.sel_row;
    let shuffle = st.shuffle;
    let repeat = st.repeat;
    let volume = st.volume;
    let search = st.search.clone();
    let playing = st.playing;
    let pos = st.pos;
    let queue = st.queue.clone();
    let rows = st.rows.clone();
    let songs = st.songs.clone();
    let scanning = st.scanning;
    let pos_ms = st.pos_ms;
    let len_ms = st.len_ms;
    let text = if dark { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let gray = if dark { rgb(152, 152, 157, 1.0) } else { rgb(134, 134, 139, 1.0) };
    let pink = rgb(250, 45, 72, 1.0);
    let line = if dark { colorf(1.0, 1.0, 1.0, 0.07) } else { colorf(0.0, 0.0, 0.0, 0.06) };
    let bg = if dark { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) };
    let side_bg = if dark { rgb(38, 38, 40, 1.0) } else { rgb(246, 246, 248, 1.0) };
    let titles = ["Recentes", "Artistas", "Álbuns", "Músicas"];
    let mut head = if view == 3 { "Músicas".to_string() } else { titles[view as usize].to_string() };
    if view == 1 && !artist_sel.is_empty() {
        head = artist_sel.clone();
    }
    if view == 2 && !album_sel.is_empty() {
        head = album_sel.clone();
    }
    let head_clone = head.clone();
    let al_list: Vec<String> = {
        let mut seen: HashSet<String> = HashSet::new();
        let mut v: Vec<String> = Vec::new();
        for sg in &songs {
            if !seen.contains(&sg.album)
                && (artist_sel.is_empty() || sg.artist == artist_sel)
                && (matches(&search, &sg.album) || matches(&search, &sg.artist))
            {
                seen.insert(sg.album.clone());
                v.push(sg.album.clone());
            }
        }
        v.sort();
        v
    };
    let ar_list: Vec<String> = {
        let mut seen: HashSet<String> = HashSet::new();
        let mut v: Vec<String> = Vec::new();
        for sg in &songs {
            if !seen.contains(&sg.artist) && matches(&search, &sg.artist) {
                seen.insert(sg.artist.clone());
                v.push(sg.artist.clone());
            }
        }
        v.sort();
        v
    };
    st.hits.clear();
    let mut art_requests: Vec<Song> = Vec::new();
    unsafe {
        rt.BeginDraw();
        let mut br = rt.CreateSolidColorBrush(&colorf(0.0, 0.0, 0.0, 1.0), None).unwrap();
        rt.Clear(Some(&bg));
        let fill = |rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, r: D2D_RECT_F, c: D2D1_COLOR_F, rad: f32| {
            br.SetColor(&c);
            if rad > 0.0 {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, br);
            } else {
                rt.FillRectangle(&r, br);
            }
        };
        let draw_text = |rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, t: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            br.SetColor(&c);
            let t16 = u16s(t);
            rt.DrawText(&t16, f, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        };
        let glyph = |rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, g: u16, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            br.SetColor(&c);
            let t16 = [g, 0];
            rt.DrawText(&t16, f, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        };
        // ---- content (clipped) ----
        let x = SB + 20.0;
        let w = sw - 20.0;
        rt.PushAxisAlignedClip(&rect(SB, TB, sw, sh), D2D1_ANTIALIAS_MODE_ALIASED);
        let mut y = TB + 30.0 - scroll;
        if (view == 1 && !artist_sel.is_empty()) || (view == 2 && !album_sel.is_empty()) {
            let back = rect(x, y - 20.0, x + 160.0, y + 4.0);
            draw_text(&rt, &br, &format!("‹ {}", if view == 1 { "Artistas" } else { "Álbuns" }), &tf_row, back, pink);
            st.hits.push(Hit { kind: 8, arg: 0, r: back });
            y += 14.0;
        }
        draw_text(&rt, &br, &head, &tf_head, rect(x, y, w, y + 34.0), text);
        if view == 2 && album_sel.is_empty() {
            let cell = 200.0f32;
            let gap = 22.0f32;
            let gx = SB + 33.0;
            let cols = (((w - gx + gap) / (cell + gap)) as i32).max(1);
            let al = &al_list;
            for (i, name) in al.iter().enumerate() {
                let cx = gx + (i as i32 % cols) as f32 * (cell + gap);
                let cy = y + (i as i32 / cols) as f32 * (cell + 52.0);
                let r = rect(cx, cy, cx + cell, cy + cell);
                if r.bottom > TB - 200.0 && r.top < sh + 100.0 {
                    let first = songs.iter().find(|s| &s.album == name);
                    let mut drawn = false;
                    if let Some(s) = first {
                        if let Some(b) = st.art.get(&s.album).cloned().flatten() {
                            rt.DrawBitmap(&b, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                            drawn = true;
                        } else {
                            art_requests.push(s.clone());
                        }
                    }
                    if !drawn {
                        fill(&rt, &br, r, if dark { rgb(58, 58, 60, 1.0) } else { rgb(229, 229, 234, 1.0) }, 8.0);
                        glyph(&rt, &br, 0xEC4F, &tf_icon_big, r, gray);
                    }
                    draw_text(&rt, &br, name, &tf_row, rect(cx, cy + cell + 6.0, cx + cell, cy + cell + 24.0), text);
                    let art0 = first.map(|s| s.artist.clone()).unwrap_or_default();
                    draw_text(&rt, &br, &art0, &tf_small, rect(cx, cy + cell + 24.0, cx + cell, cy + cell + 42.0), gray);
                }
                st.hits.push(Hit { kind: 3, arg: i as i32, r });
            }
        } else if view == 1 && artist_sel.is_empty() {
            let ar = &ar_list;
            for (i, name) in ar.iter().enumerate() {
                let r = rect(x, y, w, y + 44.0);
                br.SetColor(&if dark { rgb(72, 72, 74, 1.0) } else { rgb(209, 209, 214, 1.0) });
                rt.FillEllipse(&D2D1_ELLIPSE { point: pt(x + 20.0, y + 22.0), radiusX: 18.0, radiusY: 18.0 }, &br);
                let ini: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".to_string());
                draw_text(&rt, &br, &ini, &tf_row_r, rect(x + 2.0, y, x + 38.0, y + 44.0), text);
                draw_text(&rt, &br, name, &tf_row, rect(x + 52.0, y, w, y + 44.0), text);
                fill(&rt, &br, rect(x + 52.0, y + 44.0, w, y + 45.0), line, 0.0);
                st.hits.push(Hit { kind: 4, arg: i as i32, r });
                y += 46.0;
            }
        } else {
            let c_t = x + 30.0;
            let c_a = x + (w - x) * 0.45;
            let c_b = x + (w - x) * 0.68;
            let c_d = w - 50.0;
            draw_text(&rt, &br, "Título", &tf_small, rect(c_t, y, c_a, y + 20.0), gray);
            draw_text(&rt, &br, "Artista", &tf_small, rect(c_a, y, c_b, y + 20.0), gray);
            draw_text(&rt, &br, "Álbum", &tf_small, rect(c_b, y, c_d, y + 20.0), gray);
            y += 24.0;
            let playing_idx = if pos >= 0 && (pos as usize) < queue.len() { queue[pos as usize] as i32 } else { -1 };
            for (k, &ri) in rows.iter().enumerate() {
                let r = rect(x, y, w, y + ROWH);
                if r.bottom > TB && r.top < sh {
                    let s = &songs[ri];
                    if k as i32 == sel_row {
                        fill(&rt, &br, r, pink, 6.0);
                    } else if k % 2 == 1 {
                        fill(&rt, &br, r, line, 6.0);
                    }
                    let tc = if k as i32 == sel_row { rgb(255, 255, 255, 1.0) } else { text };
                    let sc = if k as i32 == sel_row { colorf(1.0, 1.0, 1.0, 0.85) } else { gray };
                    if ri as i32 == playing_idx {
                        glyph(&rt, &br, 0xE767, &tf_icon, rect(x + 4.0, y, x + 26.0, y + ROWH), if k as i32 == sel_row { tc } else { pink });
                    }
                    draw_text(&rt, &br, &s.title, &tf_row, rect(c_t, y, c_a - 10.0, y + ROWH), tc);
                    draw_text(&rt, &br, &s.artist, &tf_row, rect(c_a, y, c_b - 10.0, y + ROWH), sc);
                    draw_text(&rt, &br, &s.album, &tf_row, rect(c_b, y, c_d - 10.0, y + ROWH), sc);
                    if s.secs > 0.0 {
                        draw_text(&rt, &br, &mmss(s.secs), &tf_row_r, rect(c_d, y, w - 8.0, y + ROWH), sc);
                    }
                }
                st.hits.push(Hit { kind: 2, arg: k as i32, r });
                y += ROWH;
            }
            if rows.is_empty() {
                draw_text(
                    &rt,
                    &br,
                    if scanning { "Lendo a biblioteca…" } else { "Nenhuma música na pasta Música." },
                    &tf_row,
                    rect(SB, TB + 80.0, sw, TB + 160.0),
                    gray,
                );
            }
        }
        rt.PopAxisAlignedClip();
        // ---- sidebar (golden) ----
        fill(&rt, &br, rect(0.0, 0.0, SB, sh), side_bg, 0.0);
        fill(&rt, &br, rect(SB - 0.5, 0.0, SB, sh), if dark { colorf(0.0, 0.0, 0.0, 0.5) } else { colorf(0.0, 0.0, 0.0, 0.08) }, 0.0);
        draw_text(&rt, &br, "Biblioteca", &tf_sec, rect(16.0, 58.0, SB, 74.0), gray);
        let icons: [u16; 4] = [0xE823, 0xE77B, 0xE93C, 0xEC4F];
        for i in 0..4 {
            let cy = 92.0 + i as f32 * 32.0;
            let r = rect(10.0, cy - 16.0, SB - 10.0, cy + 16.0);
            let on = i == view;
            if on {
                fill(&rt, &br, r, if dark { colorf(1.0, 1.0, 1.0, 0.10) } else { colorf(0.0, 0.0, 0.0, 0.07) }, 9.0);
            }
            glyph(&rt, &br, icons[i as usize], &tf_icon, rect(26.0, r.top, 48.0, r.bottom), pink);
            draw_text(&rt, &br, titles[i as usize], if on { &tf_side_b } else { &tf_side }, rect(55.0, r.top, r.right - 6.0, r.bottom), text);
            st.hits.push(Hit { kind: 1, arg: i, r });
        }
        // ---- top bar (golden) ----
        fill(&rt, &br, rect(SB, 0.0, sw, TB), bg, 0.0);
        fill(&rt, &br, rect(SB, TB - 0.5, sw, TB), if dark { colorf(1.0, 1.0, 1.0, 0.10) } else { colorf(0.0, 0.0, 0.0, 0.09) }, 0.0);
        draw_text(&rt, &br, &head_clone, &tf_title_g, rect(SB + 20.0, 0.0, sw - 240.0, TB), if dark { colorf(1.0, 1.0, 1.0, 0.85) } else { colorf(0.0, 0.0, 0.0, 0.75) });
        let f = search_field_rect(sw);
        fill(&rt, &br, f, if dark { colorf(1.0, 1.0, 1.0, 0.08) } else { colorf(0.0, 0.0, 0.0, 0.06) }, 8.0);
        br.SetColor(&if dark { colorf(1.0, 1.0, 1.0, 0.16) } else { colorf(0.0, 0.0, 0.0, 0.12) });
        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: f, radiusX: 8.0, radiusY: 8.0 }, &br, 0.5, None);
        glyph(&rt, &br, 0xE721, &tf_icon_s, rect(f.left + 4.0, f.top, f.left + 28.0, f.bottom), gray);
        let b = rect(f.left - 8.0 - 36.0, 8.0, f.left - 8.0, 44.0);
        fill(&rt, &br, b, if dark { colorf(1.0, 1.0, 1.0, 0.08) } else { colorf(0.0, 0.0, 0.0, 0.06) }, 8.0);
        br.SetColor(&text);
        for i in 0..3 {
            let lw = 7.0 - i as f32 * 2.0;
            rt.DrawLine(pt((b.left + b.right) / 2.0 - lw, 21.0 + i as f32 * 5.0), pt((b.left + b.right) / 2.0 + lw, 21.0 + i as f32 * 5.0), &br, 1.4, None);
        }
        st.hits.push(Hit { kind: 21, arg: 0, r: b });
        // ---- player capsule (golden) ----
        let cx = (SB + sw) / 2.0;
        let pw = (702.0f32).min(sw - SB - 40.0);
        let cap = rect(cx - pw / 2.0, sh - 18.0 - 56.0, cx + pw / 2.0, sh - 18.0);
        for k in (1..=4).rev() {
            br.SetColor(&colorf(0.0, 0.0, 0.0, if dark { 0.12 } else { 0.035 }));
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: rect(cap.left - k as f32, cap.top + k as f32 * 0.8, cap.right + k as f32, cap.bottom + k as f32 * 1.6),
                    radiusX: 28.0 + k as f32,
                    radiusY: 28.0 + k as f32,
                },
                &br,
            );
        }
        fill(&rt, &br, cap, if dark { rgb(44, 44, 46, 0.96) } else { rgb(252, 252, 252, 0.97) }, 28.0);
        br.SetColor(&if dark { colorf(1.0, 1.0, 1.0, 0.12) } else { colorf(0.0, 0.0, 0.0, 0.07) });
        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cap.left + 0.25, cap.top + 0.25, cap.right - 0.25, cap.bottom - 0.25), radiusX: 27.75, radiusY: 27.75 }, &br, 0.5, None);
        let cy = (cap.top + cap.bottom) / 2.0;
        let has = pos >= 0 && (pos as usize) < queue.len();
        let off = if dark { colorf(1.0, 1.0, 1.0, 0.35) } else { colorf(0.0, 0.0, 0.0, 0.28) };
        let btns: [(i32, u16, f32, bool, bool); 5] = [
            (0, 0xE8B1, 24.0, false, shuffle),
            (1, 0xE892, 56.0, false, false),
            (2, if playing { 0xE769 } else { 0xE768 }, 92.0, true, false),
            (3, 0xE893, 128.0, false, false),
            (4, if repeat == 2 { 0xE8ED } else { 0xE8EE }, 160.0, false, repeat != 0),
        ];
        for (id, g, bx, big, on) in btns {
            let r = rect(cap.left + bx - 15.0, cy - 15.0, cap.left + bx + 15.0, cy + 15.0);
            glyph(&rt, &br, g, if big { &tf_icon_big } else { &tf_icon_s }, r, if on { pink } else if has || id == 2 { text } else { off });
            st.hits.push(Hit { kind: 5, arg: id, r });
        }
        let mid = rect(cap.left + 190.0, cap.top + 6.0, cap.right - 150.0, cap.bottom - 6.0);
        if has {
            let s = &songs[queue[pos as usize]];
            let art_r = rect(mid.left, cy - 20.0, mid.left + 40.0, cy + 20.0);
            let mut drawn = false;
            if let Some(b) = st.art.get(&s.album).cloned().flatten() {
                rt.DrawBitmap(&b, Some(&art_r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                drawn = true;
            } else {
                art_requests.push(s.clone());
            }
            if !drawn {
                fill(&rt, &br, art_r, if dark { rgb(72, 72, 74, 1.0) } else { rgb(220, 220, 225, 1.0) }, 6.0);
            }
            let tx = art_r.right + 10.0;
            draw_text(&rt, &br, &s.title, &tf_lcd_l, rect(tx, cy - 19.0, mid.right, cy - 3.0), text);
            draw_text(&rt, &br, &s.artist, &tf_lcd_sub_l, rect(tx, cy - 3.0, mid.right, cy + 11.0), gray);
            let pos_s = pos_ms as f64 / 1000.0;
            let len_s = (len_ms as f64 / 1000.0).max(s.secs);
            let bar = rect(tx, cy + 15.0, mid.right, cy + 17.5);
            fill(&rt, &br, bar, if dark { colorf(1.0, 1.0, 1.0, 0.15) } else { colorf(0.0, 0.0, 0.0, 0.10) }, 1.25);
            if len_s > 0.0 {
                fill(&rt, &br, rect(bar.left, bar.top, bar.left + (bar.right - bar.left) * (pos_s / len_s).clamp(0.0, 1.0) as f32, bar.bottom), gray, 1.25);
            }
            st.hits.push(Hit { kind: 6, arg: 0, r: rect(bar.left, bar.top - 6.0, bar.right, bar.bottom + 6.0) });
        } else {
            glyph(&rt, &br, 0xEC4F, &tf_icon_big, mid, off);
        }
        glyph(&rt, &br, 0xE8FD, &tf_icon_s, rect(cap.right - 140.0, cy - 15.0, cap.right - 112.0, cy + 15.0), text);
        let vol = rect(cap.right - 84.0, cy - 1.5, cap.right - 24.0, cy + 1.5);
        glyph(&rt, &br, 0xE767, &tf_icon_s, rect(vol.left - 26.0, cy - 12.0, vol.left - 4.0, cy + 12.0), text);
        fill(&rt, &br, vol, if dark { colorf(1.0, 1.0, 1.0, 0.15) } else { colorf(0.0, 0.0, 0.0, 0.12) }, 1.5);
        fill(&rt, &br, rect(vol.left, vol.top, vol.left + (vol.right - vol.left) * volume, vol.bottom), gray, 1.5);
        st.hits.push(Hit { kind: 7, arg: 0, r: rect(vol.left - 4.0, cy - 10.0, vol.right + 4.0, cy + 10.0) });
        let _ = rt.EndDraw(None, None);
        let _ = search;
    }
    drop(st);
    for s in art_requests {
        art_for(hwnd, &s);
    }
}

// ---------- window procedure ----------

unsafe extern "system" fn wnd_proc(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            paint(hwnd);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let mut st = state().lock().unwrap();
            if let Some(rt) = st.rt.clone() {
                let wpx = (l.0 as u32 & 0xFFFF) as u32;
                let hpx = ((l.0 as u32 >> 16) & 0xFFFF) as u32;
                let _ = rt.Resize(&D2D_SIZE_U { width: wpx, height: hpx });
            }
            drop(st);
            layout_search(hwnd);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = l.0 as *const RECT;
            let _ = SetWindowPos(hwnd, None, (*r).left, (*r).top, (*r).right - (*r).left, (*r).bottom - (*r).top, SWP_NOZORDER | SWP_NOACTIVATE);
            layout_search(hwnd);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            let (open, playing) = {
                let st = state().lock().unwrap();
                (st.player_open, st.playing)
            };
            if open && playing {
                let pos = player_pos_ms();
                let len = player_len_ms();
                let mut st = state().lock().unwrap();
                st.pos_ms = pos;
                if len > 0 {
                    st.len_ms = len;
                }
                drop(st);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_SCAN => {
            let boxed = Box::from_raw(l.0 as *mut Vec<Song>);
            let nv = *boxed;
            {
                let mut st = state().lock().unwrap();
                let mut qp: Vec<String> = Vec::new();
                for &i in &st.queue {
                    qp.push(st.songs[i].path.clone());
                }
                // Keep songs added by PlayFile that the scan did not see.
                let mut merged = nv;
                for s in st.songs.iter() {
                    if !merged.iter().any(|n| n.path.eq_ignore_ascii_case(&s.path)) {
                        merged.push(s.clone());
                    }
                }
                st.songs = merged;
                st.queue.clear();
                for p in &qp {
                    if let Some(i) = st.songs.iter().position(|s| s.path.eq_ignore_ascii_case(p)) {
                        st.queue.push(i);
                    }
                }
                st.scanning = false;
            }
            build_rows();
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_ART => {
            let boxed = Box::from_raw(l.0 as *mut ArtData);
            let d = *boxed;
            let mut st = state().lock().unwrap();
            if !d.px.is_empty() {
                if let Some(rt) = st.rt.clone() {
                    let props = D2D1_BITMAP_PROPERTIES {
                        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                        dpiX: 96.0,
                        dpiY: 96.0,
                    };
                    let bmp = unsafe { rt.CreateBitmap(D2D_SIZE_U { width: d.w, height: d.h }, Some(d.px.as_ptr() as *const c_void), d.w * 4, &props) };
                    st.art.insert(d.album.clone(), bmp.ok());
                } else {
                    st.art.insert(d.album.clone(), None);
                }
            } else {
                st.art.insert(d.album.clone(), None);
            }
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_ENDED => {
            let repeat = state().lock().unwrap().repeat;
            if repeat == 2 {
                let pos = state().lock().unwrap().pos;
                play_index(hwnd, pos);
            } else {
                next_track(hwnd, 1);
            }
            LRESULT(0)
        }
        WM_SMTC_NEXT => {
            next_track(hwnd, 1);
            LRESULT(0)
        }
        WM_SMTC_PREV => {
            let pos_s = state().lock().unwrap().pos_ms as f64 / 1000.0;
            if pos_s > 3.0 {
                player_seek(0);
            } else {
                next_track(hwnd, -1);
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            let cd = l.0 as *const COPYDATASTRUCT;
            if (*cd).dwData == COPYDATA_MUSICA && (*cd).cbData >= 2 {
                let n = ((*cd).cbData as usize) / 2;
                let mut p = String::from_utf16_lossy(std::slice::from_raw_parts((*cd).lpData as *const u16, n));
                while p.ends_with('\0') {
                    p.pop();
                }
                play_file(hwnd, &p);
            }
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
            LRESULT(1)
        }
        WM_MOUSEWHEEL => {
            let delta = ((w.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut st = state().lock().unwrap();
            st.scroll = (st.scroll - delta / 120.0 * 80.0).max(0.0);
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let sc = scale(hwnd);
            let x = (l.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((l.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            let dbl = m == WM_LBUTTONDBLCLK;
            for hit in state().lock().unwrap().hits.clone().iter().rev() {
                if x < hit.r.left || x >= hit.r.right || y < hit.r.top || y >= hit.r.bottom {
                    continue;
                }
                match hit.kind {
                    1 => {
                        let mut st = state().lock().unwrap();
                        st.view = hit.arg;
                        st.artist_sel.clear();
                        st.album_sel.clear();
                        st.scroll = 0.0;
                        st.sel_row = -1;
                        drop(st);
                        build_rows();
                    }
                    8 => {
                        let mut st = state().lock().unwrap();
                        if st.view == 1 {
                            st.artist_sel.clear();
                        } else {
                            st.album_sel.clear();
                        }
                        st.scroll = 0.0;
                        st.sel_row = -1;
                        drop(st);
                        build_rows();
                    }
                    21 => {
                        let sort_by = state().lock().unwrap().sort_by;
                        let items = [
                            (100, "Ordem Padrão", sort_by == 0),
                            (101, "Título", sort_by == 1),
                            (102, "Artista", sort_by == 2),
                            (103, "Álbum", sort_by == 3),
                        ];
                        let c = {
                            let menu = match CreatePopupMenu() {
                                Ok(m) => m,
                                Err(_) => break,
                            };
                            for (id, label, checked) in items {
                                let w = w16z(label);
                                let mut flags = MF_STRING.0;
                                if checked {
                                    flags |= MF_CHECKED.0;
                                }
                                let _ = AppendMenuW(menu, MENU_ITEM_FLAGS(flags), id as usize, PCWSTR(w.as_ptr()));
                            }
                            let mut scr = POINT { x: (hit.r.left * sc) as i32, y: (hit.r.bottom * sc) as i32 };
                            let _ = ClientToScreen(hwnd, &mut scr);
                            let c = TrackPopupMenu(menu, TPM_RETURNCMD, scr.x, scr.y, 0, hwnd, None);
                            let _ = DestroyMenu(menu);
                            c.0
                        };
                        if c >= 100 {
                            state().lock().unwrap().sort_by = c - 100;
                            build_rows();
                        }
                    }
                    2 => {
                        state().lock().unwrap().sel_row = hit.arg;
                        if dbl {
                            let list = state().lock().unwrap().rows.clone();
                            play_from(hwnd, &list, hit.arg as usize);
                        }
                    }
                    3 => {
                        let al = albums();
                        if let Some(name) = al.get(hit.arg as usize) {
                            state().lock().unwrap().album_sel = name.clone();
                            state().lock().unwrap().scroll = 0.0;
                            state().lock().unwrap().sel_row = -1;
                            build_rows();
                            if dbl {
                                let list = state().lock().unwrap().rows.clone();
                                if !list.is_empty() {
                                    play_from(hwnd, &list, 0);
                                }
                            }
                        }
                    }
                    4 => {
                        let ar = artists();
                        if let Some(name) = ar.get(hit.arg as usize) {
                            state().lock().unwrap().artist_sel = name.clone();
                            state().lock().unwrap().scroll = 0.0;
                            state().lock().unwrap().sel_row = -1;
                            build_rows();
                        }
                    }
                    5 => match hit.arg {
                        0 => {
                            let mut st = state().lock().unwrap();
                            st.shuffle = !st.shuffle;
                        }
                        1 => {
                            let pos_s = state().lock().unwrap().pos_ms as f64 / 1000.0;
                            if pos_s > 3.0 {
                                player_seek(0);
                            } else {
                                next_track(hwnd, -1);
                            }
                        }
                        2 => toggle_play(hwnd),
                        3 => next_track(hwnd, 1),
                        _ => {
                            let mut st = state().lock().unwrap();
                            st.repeat = (st.repeat + 1) % 3;
                        }
                    },
                    6 => {
                        let len = state().lock().unwrap().len_ms;
                        if len > 0 {
                            let f = ((x - hit.r.left) / (hit.r.right - hit.r.left)).clamp(0.0, 1.0);
                            let ms = (f as f64 * len as f64) as u64;
                            player_seek(ms);
                            state().lock().unwrap().pos_ms = ms;
                        }
                    }
                    7 => {
                        let v = ((x - hit.r.left - 4.0) / (hit.r.right - hit.r.left - 8.0)).clamp(0.0, 1.0);
                        state().lock().unwrap().volume = v;
                        player_set_volume();
                    }
                    _ => continue,
                }
                invalidate(hwnd);
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let (sel_row, rows_len, rows) = {
                let st = state().lock().unwrap();
                (st.sel_row, st.rows.len(), st.rows.clone())
            };
            match w.0 as u32 {
                v if v == VK_SPACE.0 as u32 => toggle_play(hwnd),
                v if ctrl && v == VK_RIGHT.0 as u32 => next_track(hwnd, 1),
                v if ctrl && v == VK_LEFT.0 as u32 => next_track(hwnd, -1),
                v if ctrl && v == VK_UP.0 as u32 => {
                    let mut st = state().lock().unwrap();
                    st.volume = (st.volume + 0.1).min(1.0);
                    drop(st);
                    player_set_volume();
                }
                v if ctrl && v == VK_DOWN.0 as u32 => {
                    let mut st = state().lock().unwrap();
                    st.volume = (st.volume - 0.1).max(0.0);
                    drop(st);
                    player_set_volume();
                }
                v if ctrl && v == 87 => {
                    let _ = DestroyWindow(hwnd);
                }
                v if v == VK_RETURN.0 as u32 && sel_row >= 0 => play_from(hwnd, &rows, sel_row as usize),
                v if (v == VK_UP.0 as u32 || v == VK_DOWN.0 as u32) && rows_len > 0 => {
                    let mut st = state().lock().unwrap();
                    st.sel_row = (st.sel_row + if v == VK_UP.0 as u32 { -1 } else { 1 }).clamp(0, rows_len as i32 - 1);
                }
                _ => {}
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let edit = state().lock().unwrap().search_edit;
            if Some(HWND(l.0 as *mut c_void)) == edit {
                let dark = dark_mode();
                let hdc = HDC(w.0 as *mut c_void);
                let _ = SetBkColor(hdc, COLORREF(if dark { 0x1E1E1E } else { 0xFFFFFF }));
                let _ = SetTextColor(hdc, COLORREF(if dark { 0xF5F5F7 } else { 0x1D1D1F }));
                if let Some(b) = state().lock().unwrap().search_brush {
                    return LRESULT(b.0 as isize);
                }
            }
            DefWindowProcW(hwnd, m, w, l)
        }
        WM_COMMAND => {
            let edit = state().lock().unwrap().search_edit;
            if Some(HWND(l.0 as *mut c_void)) == edit && ((w.0 as u32) >> 16) == EN_CHANGE {
                let mut buf = [0u16; 512];
                let n = GetWindowTextW(edit.unwrap(), &mut buf);
                let q = String::from_utf16_lossy(&buf[..n as usize]);
                let mut st = state().lock().unwrap();
                if st.search != q {
                    st.search = q;
                    st.scroll = 0.0;
                    st.sel_row = -1;
                    drop(st);
                    build_rows();
                    invalidate(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            player_close();
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, m, w, l),
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let instance = GetModuleHandleW(None)?;

        let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        let arg = args.iter().find(|a| *a != "--foto").cloned().unwrap_or_default();
        if let Ok(other) = FindWindowW(w!("MusicaJanela"), None) {
            if !arg.is_empty() {
                let a_w = w16z(&arg);
                let cd = COPYDATASTRUCT {
                    dwData: COPYDATA_MUSICA,
                    cbData: ((arg.len() + 1) * 2) as u32,
                    lpData: a_w.as_ptr() as *mut c_void,
                };
                let mut r: usize = 0;
                let _ = SendMessageTimeoutW(other, WM_COPYDATA, WPARAM(0), LPARAM(&cd as *const COPYDATASTRUCT as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut r as *mut usize));
            } else {
                if IsIconic(other).as_bool() {
                    let _ = ShowWindow(other, SW_RESTORE);
                }
                let _ = SetForegroundWindow(other);
            }
            return Ok(());
        }

        let dw = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)?;
        state().lock().unwrap().dw = Some(dw.clone());
        make_fonts();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("MusicaJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let mon = MonitorFromPoint(cur, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let w = 1145;
        let h = 735.min(mi.rcWork.bottom - mi.rcWork.top - 40);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("MusicaJanela"),
            w!("Música"),
            WS_OVERLAPPEDWINDOW,
            mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - w) / 2,
            mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - h) / 2,
            w,
            h,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        state().lock().unwrap().hwnd_raw = hwnd.0 as isize;
        let dark = BOOL(if dark_mode() { 1 } else { 0 });
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const BOOL as *const c_void, 4);

        // Search field: a real child EDIT inside the glass search capsule.
        let font = CreateFontW(-14, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, w!("Segoe UI"));
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            10,
            10,
            hwnd,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        let _ = SendMessageW(edit, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        let cue = w16z("Buscar em Músicas");
        let _ = SendMessageW(edit, EM_SETCUEBANNER, WPARAM(0), LPARAM(cue.as_ptr() as isize));
        let brush = CreateSolidBrush(COLORREF(if dark_mode() { 0x1E1E1E } else { 0xFFFFFF }));
        {
            let mut st = state().lock().unwrap();
            st.search_edit = Some(edit);
            st.search_brush = Some(brush);
            st.search_font = Some(font);
        }
        layout_search(hwnd);
        build_rows();
        start_scan(hwnd);
        // Create the WinRT player now so SMTC / volume exist before the
        // first song is played.
        let _ = ensure_player(hwnd);
        let _ = SetTimer(hwnd, 1, 500, None);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        if !arg.is_empty() {
            play_file(hwnd, &arg);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
