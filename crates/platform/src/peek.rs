//! Instant Spacebar File Preview (QuickLook / Peek) for Explorer and Windows Soul.
use crate::image::Pixels;
use crate::util::{hwnd, text};
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub enum PeekKind {
    Image { width: u32, height: u32, pixels: Pixels },
    Text { lines: Vec<String>, lang: String, total_lines: usize, truncated: bool },
    Folder { items: Vec<(String, bool, u64)>, total_items: usize },
    Binary { kind_label: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeekData {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub size: u64,
    pub modified: i64,
    pub is_dir: bool,
    pub kind: PeekKind,
}

/// Fast check safe to run on the keyboard hook thread: is the user currently browsing
/// files in Windows Explorer or on the Desktop (and NOT typing in a rename/search/address box)?
pub fn is_explorer_file_list() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let fg_cls = class_name(fg);
        if !matches!(fg_cls.as_str(), "CabinetWClass" | "Progman" | "WorkerW") {
            return false;
        }
        let tid = GetWindowThreadProcessId(fg, None);
        let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(tid, &mut gui).is_err() {
            return false;
        }
        let focus = if !gui.hwndFocus.0.is_null() { gui.hwndFocus } else { fg };
        let focus_cls = class_name(focus);
        // Never hijack Space while renaming a file, typing in search, address bar, or WinUI text box.
        if matches!(
            focus_cls.as_str(),
            "Edit"
                | "RichEdit20W"
                | "RichEditD2DPT"
                | "SearchEditBoxWrapperClass"
                | "Windows.UI.Core.CoreWindow"
                | "Windows.UI.Input.InputSite.WindowClass"
                | "Microsoft.UI.Content.DesktopChildSiteBridge"
                | "AutoSuggestBox"
        ) {
            return false;
        }
        // Only trigger inside actual file-list controls (Explorer Details/Icons view or Desktop ListView).
        matches!(focus_cls.as_str(), "DirectUIHWND" | "SysListView32" | "SHELLDLL_DefView" | "CabinetWClass")
    }
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 96];
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    text(&buf[..n.min(buf.len())])
}

/// Read the currently focused/selected file path from the foreground Explorer window or Desktop via Shell COM.
/// Must be called on a worker thread (initializes STA COM).
pub fn explorer_selection() -> Option<String> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return None;
        }
        let fg_cls = class_name(fg);
        let is_desktop = matches!(fg_cls.as_str(), "Progman" | "WorkerW");
        if !is_desktop && fg_cls != "CabinetWClass" {
            return None;
        }
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = query_shell_selection(fg, is_desktop);
        if com.is_ok() {
            CoUninitialize();
        }
        result
    }
}

unsafe fn query_shell_selection(fg: HWND, is_desktop: bool) -> Option<String> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
        if is_desktop {
            let empty = windows::Win32::System::Variant::VARIANT::default();
            let mut hwnd_out = 0i32;
            let disp = windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd_out, SWFO_NEEDDISPATCH).ok()?;
            return selected_from_dispatch(&disp);
        }
        let count = windows.Count().ok()?;
        for i in 0..count {
            let idx = windows::Win32::System::Variant::VARIANT::from(i);
            let Ok(disp) = windows.Item(&idx) else { continue };
            let Ok(sp) = disp.cast::<windows::Win32::System::Com::IServiceProvider>() else { continue };
            let Ok(browser) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
            let Ok(bh) = browser.GetWindow() else { continue };
            // Match either the top-level Explorer frame or an active tab child of the foreground frame.
            if bh == fg || GetAncestor(bh, GA_ROOT) == fg {
                if let Some(p) = selected_from_browser(&browser) {
                    return Some(p);
                }
            }
        }
        None
    }
}

unsafe fn selected_from_dispatch(disp: &IDispatch) -> Option<String> {
    unsafe {
        let sp: windows::Win32::System::Com::IServiceProvider = disp.cast().ok()?;
        let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
        selected_from_browser(&browser)
    }
}

unsafe fn selected_from_browser(browser: &IShellBrowser) -> Option<String> {
    unsafe {
        let view: IShellView = browser.QueryActiveShellView().ok()?;
        let fv: IFolderView = view.cast().ok()?;
        // Prefer the focused item if selected, otherwise first selected item.
        let folder: IShellFolder = fv.GetFolder().ok()?;
        let pf: IPersistFolder2 = folder.cast().ok()?;
        let dir_pidl = pf.GetCurFolder().ok()?;
        let item_pidl: *mut ITEMIDLIST = if let Ok(idx) = fv.GetFocusedItem() { fv.Item(idx).ok() } else { None }.or_else(|| {
            let mut idx = 0;
            // Fallback to first item only if count of selected items > 0
            if fv.ItemCount(SVGIO_SELECTION).unwrap_or(0) > 0 {
                // Use IFolderView::Items(SVGIO_SELECTION) via IEnumIDList
                if let Ok(en) = fv.Items::<IEnumIDList>(SVGIO_SELECTION) {
                    let mut p = [std::ptr::null_mut()];
                    let mut fetched = 0u32;
                    if en.Next(&mut p, Some(&mut fetched)).is_ok() && fetched == 1 {
                        return Some(p[0]);
                    }
                }
                idx = 0;
            }
            let _ = idx;
            None
        })?;
        // Ensure at least one item is actually selected so Space on blank whitespace doesn't peek.
        if fv.ItemCount(SVGIO_SELECTION).unwrap_or(0) == 0 {
            CoTaskMemFree(Some(item_pidl as _));
            CoTaskMemFree(Some(dir_pidl as _));
            return None;
        }
        let full = ILCombine(Some(dir_pidl), Some(item_pidl));
        CoTaskMemFree(Some(item_pidl as _));
        CoTaskMemFree(Some(dir_pidl as _));
        if full.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let ok = SHGetPathFromIDListW(full, &mut buf).as_bool();
        CoTaskMemFree(Some(full as _));
        let path = text(&buf);
        (ok && !path.is_empty()).then_some(path)
    }
}

/// Inspect a local file or folder quickly (<10 ms typical) for instant glass QuickLook preview.
pub fn inspect(path: &str) -> Option<PeekData> {
    let p = Path::new(path);
    let meta = std::fs::metadata(p).ok()?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    let is_dir = meta.is_dir();
    let size = if is_dir { 0 } else { meta.len() };

    let kind = if is_dir {
        inspect_folder(p)
    } else if is_image_ext(&ext) {
        if let Some((pixels, width, height)) = load_preview_image(path) {
            PeekKind::Image { width, height, pixels }
        } else {
            PeekKind::Binary { kind_label: label_for_ext(&ext) }
        }
    } else if let Some(text_kind) = try_inspect_text(p, &ext, size) {
        text_kind
    } else {
        PeekKind::Binary { kind_label: label_for_ext(&ext) }
    };

    Some(PeekData { path: path.to_string(), name, ext, size, modified, is_dir, kind })
}

fn inspect_folder(p: &Path) -> PeekKind {
    let mut entries: Vec<(String, bool, u64)> = Vec::new();
    let mut total = 0usize;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            total += 1;
            if entries.len() < 120 {
                let name = e.file_name().to_string_lossy().into_owned();
                let (dir, sz) = e.metadata().map(|m| (m.is_dir(), if m.is_dir() { 0 } else { m.len() })).unwrap_or((false, 0));
                entries.push((name, dir, sz));
            }
        }
    }
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase())));
    entries.truncate(16);
    PeekKind::Folder { items: entries, total_items: total }
}

fn load_preview_image(path: &str) -> Option<(Pixels, u32, u32)> {
    let full = crate::image::load(path, 760).ok()?;
    let (w, h) = (full.w, full.h);
    Some((full, w, h))
}

fn is_image_ext(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "ico" | "tif" | "tiff")
}

fn is_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "py"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "html"
            | "htm"
            | "css"
            | "scss"
            | "sql"
            | "ps1"
            | "bat"
            | "cmd"
            | "sh"
            | "csv"
            | "tsv"
            | "log"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "c"
            | "cpp"
            | "cc"
            | "h"
            | "hpp"
            | "cs"
            | "go"
            | "java"
            | "kt"
            | "swift"
            | "rb"
            | "php"
            | "lua"
            | "gitignore"
            | "dockerfile"
            | "lock"
    )
}

fn try_inspect_text(p: &Path, ext: &str, size: u64) -> Option<PeekKind> {
    if !is_text_ext(ext) && size > 64 * 1024 {
        return None;
    }
    use std::io::Read;
    let mut f = std::fs::File::open(p).ok()?;
    let mut buf = vec![0u8; (size as usize).min(48 * 1024)];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);

    let decoded = if buf.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = buf[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        String::from_utf16_lossy(&u16s)
    } else if buf.starts_with(&[0xFE, 0xFF]) {
        let u16s: Vec<u16> = buf[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        String::from_utf16_lossy(&u16s)
    } else {
        // Reject likely binary blobs containing NUL bytes.
        if buf.contains(&0) {
            return None;
        }
        String::from_utf8_lossy(&buf).into_owned()
    };

    let all: Vec<&str> = decoded.lines().collect();
    let total_lines = all.len();
    let truncated = size > 48 * 1024 || total_lines > 36;
    let lines: Vec<String> = all.into_iter().take(36).map(|l| l.replace('\t', "    ").chars().take(120).collect()).collect();
    let lang = if ext.is_empty() { "Text".into() } else { ext.to_ascii_uppercase() };
    Some(PeekKind::Text { lines, lang, total_lines, truncated })
}

fn label_for_ext(ext: &str) -> String {
    match ext {
        "pdf" => "PDF Document",
        "mp4" | "mkv" | "mov" | "avi" | "webm" => "Video File",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" => "Audio File",
        "zip" | "7z" | "rar" | "tar" | "gz" => "Archive",
        "exe" | "msi" | "msix" => "Application / Installer",
        "docx" | "doc" | "rtf" => "Word Document",
        "xlsx" | "xls" => "Spreadsheet",
        "pptx" | "ppt" => "Presentation",
        "blend" | "glb" | "gltf" | "fbx" | "obj" => "3D Model",
        "" => "File",
        _ => return format!("{} File", ext.to_ascii_uppercase()),
    }
    .into()
}

/// Ensure `hwnd` import stays used for any future focus helpers.
#[allow(dead_code)]
fn _hwnd_check(h: isize) -> HWND {
    hwnd(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_text_and_folder_cleanly() {
        let dir = std::env::temp_dir().join(format!("soul-peek-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.rs");
        std::fs::write(&file, "fn main() {\n    println!(\"hello\");\n}\n").unwrap();

        let p = inspect(file.to_str().unwrap()).expect("peek text");
        assert_eq!(p.name, "sample.rs");
        match p.kind {
            PeekKind::Text { lines, lang, total_lines, truncated } => {
                assert_eq!(lang, "RS");
                assert_eq!(total_lines, 3);
                assert!(!truncated);
                assert_eq!(lines[0], "fn main() {");
            }
            other => panic!("unexpected peek kind: {other:?}"),
        }

        let d = inspect(dir.to_str().unwrap()).expect("peek folder");
        assert!(d.is_dir);
        match d.kind {
            PeekKind::Folder { items, total_items } => {
                assert_eq!(total_items, 1);
                assert_eq!(items[0].0, "sample.rs");
            }
            other => panic!("unexpected dir kind: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
