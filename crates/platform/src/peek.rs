//! Instant Spacebar File Preview (QuickLook / Peek) for Explorer and Windows Soul.
use crate::image::Pixels;
use crate::util::{hwnd, take, text};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use windows::core::*;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_Audio_EncodingBitrate, PKEY_Author, PKEY_Document_PageCount, PKEY_Image_HorizontalSize, PKEY_Image_VerticalSize, PKEY_Media_Duration, PKEY_Music_Artist, PKEY_Title, PKEY_Video_FrameHeight,
    PKEY_Video_FrameWidth,
};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TEXT_MAX_BYTES: usize = 256 * 1024;
const TEXT_MAX_LINES: usize = 500;
const TEXT_MAX_LINE_CHARS: usize = 200;
const FOLDER_MAX_ITEMS: usize = 200;
const FOLDER_SCAN_CAP: usize = 1000;
const ARCHIVE_MAX_ITEMS: usize = 200;
const ARCHIVE_SCAN_CAP: usize = 1000;
const ARCHIVE_MAX_CD_BYTES: u64 = 8 * 1024 * 1024;
const ARCHIVE_MAX_ENTRIES_WALK: usize = 50_000;
const PDF_MAX_RENDER_DIM: u32 = 1024;
const PDF_MAX_STREAM_BYTES: u64 = 64 * 1024 * 1024;
const PDF_MAX_PNG_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum PeekKind {
    Image { width: u32, height: u32, pixels: Pixels },
    Pdf { page: u32, page_count: u32, width: u32, height: u32, pixels: Pixels },
    Text { lines: Vec<String>, lang: String, total_lines: usize, truncated: bool },
    Folder { items: Vec<(String, bool, u64)>, total_items: usize },
    Archive { items: Vec<(String, bool, u64)>, total_items: usize, total_uncompressed: u64 },
    Thumbnail { kind_label: String, width: u32, height: u32, pixels: Pixels, is_icon: bool, meta: Vec<String> },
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

unsafe fn active_explorer_tab(fg: HWND) -> Option<HWND> {
    unsafe {
        let mut first: Option<HWND> = None;
        let mut cur = HWND::default();
        while let Ok(child) = FindWindowExW(Some(fg), (!cur.0.is_null()).then_some(cur), w!("ShellTabWindowClass"), None) {
            if child.0.is_null() {
                break;
            }
            if first.is_none() {
                first = Some(child);
            }
            if IsWindowVisible(child).as_bool() {
                return Some(child);
            }
            cur = child;
        }
        first
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BrowserMatch {
    ActiveTab,
    ForegroundFrame,
    None,
}

/// Choose the winning browser index: active Explorer tab wins immediately (even if
/// its selection is empty), and only if no browser matched the active tab do we
/// fall back to a browser whose window equals the foreground `CabinetWClass` frame.
fn pick_tab_or_frame_browser(matches: &[BrowserMatch]) -> Option<usize> {
    if let Some(idx) = matches.iter().position(|&m| m == BrowserMatch::ActiveTab) {
        return Some(idx);
    }
    matches.iter().position(|&m| m == BrowserMatch::ForegroundFrame)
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
        // On Windows 11 tabbed File Explorer, resolve the active ShellTabWindowClass child first
        // so we never read a selection from an inactive tab. If no browser matches the active tab
        // (e.g. a future Explorer build exposing CabinetWClass directly), fall back to `bh == fg`.
        // On Windows 10 (no tab child), fall back to matching the foreground CabinetWClass frame.
        let active_tab = active_explorer_tab(fg);
        let count = windows.Count().ok()?;
        if let Some(tab) = active_tab {
            let mut browsers: Vec<IShellBrowser> = Vec::new();
            let mut kinds: Vec<BrowserMatch> = Vec::new();
            for i in 0..count {
                let idx = windows::Win32::System::Variant::VARIANT::from(i);
                let Ok(disp) = windows.Item(&idx) else { continue };
                let Ok(sp) = disp.cast::<windows::Win32::System::Com::IServiceProvider>() else { continue };
                let Ok(browser) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
                let Ok(bh) = browser.GetWindow() else { continue };
                let kind = if bh == tab || IsChild(tab, bh).as_bool() {
                    BrowserMatch::ActiveTab
                } else if bh == fg {
                    BrowserMatch::ForegroundFrame
                } else {
                    BrowserMatch::None
                };
                if kind != BrowserMatch::None {
                    browsers.push(browser);
                    kinds.push(kind);
                }
            }
            return pick_tab_or_frame_browser(&kinds).and_then(|idx| selected_from_browser(&browsers[idx]));
        }
        for i in 0..count {
            let idx = windows::Win32::System::Variant::VARIANT::from(i);
            let Ok(disp) = windows.Item(&idx) else { continue };
            let Ok(sp) = disp.cast::<windows::Win32::System::Com::IServiceProvider>() else { continue };
            let Ok(browser) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
            let Ok(bh) = browser.GetWindow() else { continue };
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
        let path = SHGetNameFromIDList(full, SIGDN_FILESYSPATH).ok().map(take).unwrap_or_default();
        CoTaskMemFree(Some(full as _));
        (!path.is_empty()).then_some(path)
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
            inspect_shell_preview(path, &ext).unwrap_or_else(|| PeekKind::Binary { kind_label: label_for_ext(&ext) })
        }
    } else if ext == "pdf" {
        if let Some((page, page_count, pixels)) = render_pdf_page(path, 0) {
            let (width, height) = (pixels.w, pixels.h);
            PeekKind::Pdf { page, page_count, width, height, pixels }
        } else {
            inspect_shell_preview(path, &ext).unwrap_or_else(|| PeekKind::Binary { kind_label: label_for_ext(&ext) })
        }
    } else if ext == "zip" {
        if let Some(archive) = try_inspect_zip(p) {
            archive
        } else {
            inspect_shell_preview(path, &ext).unwrap_or_else(|| PeekKind::Binary { kind_label: label_for_ext(&ext) })
        }
    } else if let Some(text_kind) = try_inspect_text(p, &ext, size) {
        text_kind
    } else {
        inspect_shell_preview(path, &ext).unwrap_or_else(|| PeekKind::Binary { kind_label: label_for_ext(&ext) })
    };

    Some(PeekData { path: path.to_string(), name, ext, size, modified, is_dir, kind })
}

fn inspect_folder(p: &Path) -> PeekKind {
    let mut entries: Vec<(String, bool, u64)> = Vec::new();
    let mut total = 0usize;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            total += 1;
            if entries.len() < FOLDER_SCAN_CAP {
                let name = e.file_name().to_string_lossy().into_owned();
                let (dir, sz) = e.metadata().map(|m| (m.is_dir(), if m.is_dir() { 0 } else { m.len() })).unwrap_or((false, 0));
                entries.push((name, dir, sz));
            }
        }
    }
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase())));
    entries.truncate(FOLDER_MAX_ITEMS);
    PeekKind::Folder { items: entries, total_items: total }
}

/// Render a single 0-based page of a local PDF file via WinRT `Windows.Data.Pdf.PdfDocument`.
/// Must be called on a background worker thread (not STA-blocked). Returns `(actual_page, page_count, pixels)`.
pub fn render_pdf_page(path: &str, page: u32) -> Option<(u32, u32, Pixels)> {
    let doc = load_pdf_document(path)?;
    let page_count = doc.PageCount().ok()?;
    if page_count == 0 {
        return None;
    }
    let idx = page.min(page_count - 1);
    let pdf_page = doc.GetPage(idx).ok()?;
    let sz = pdf_page.Size().ok()?;
    let (pw, ph) = (sz.Width.max(1.0), sz.Height.max(1.0));
    let scale = (PDF_MAX_RENDER_DIM as f32 / pw.max(ph)).min(2.0);
    let dst_w = ((pw * scale).round() as u32).clamp(1, PDF_MAX_RENDER_DIM);
    let dst_h = ((ph * scale).round() as u32).clamp(1, PDF_MAX_RENDER_DIM);

    let opts = PdfPageRenderOptions::new().ok()?;
    opts.SetDestinationWidth(dst_w).ok()?;
    opts.SetDestinationHeight(dst_h).ok()?;

    let stream = InMemoryRandomAccessStream::new().ok()?;
    pdf_page.RenderWithOptionsToStreamAsync(&stream, &opts).ok()?.join().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > PDF_MAX_PNG_BYTES {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.join().ok()? as usize;
    if loaded == 0 {
        return None;
    }
    let mut bytes = vec![0u8; loaded];
    reader.ReadBytes(&mut bytes).ok()?;
    let pixels = crate::image::decode(&bytes, PDF_MAX_RENDER_DIM).ok()?;
    Some((idx, page_count, pixels))
}

fn load_pdf_document(path: &str) -> Option<PdfDocument> {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| Path::new(path).to_path_buf());
    let clean = abs.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    if let Ok(file) = StorageFile::GetFileFromPathAsync(&HSTRING::from(&clean)).and_then(|op| op.join()) {
        if let Ok(doc) = PdfDocument::LoadFromFileAsync(&file).and_then(|op| op.join()) {
            return Some(doc);
        }
    }
    // Fallback for long (>260 char) paths where StorageFile::GetFileFromPathAsync may reject the path.
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > PDF_MAX_STREAM_BYTES {
        return None;
    }
    let f = std::fs::File::open(path).ok()?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    f.take(PDF_MAX_STREAM_BYTES).read_to_end(&mut buf).ok()?;
    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0).ok()?).ok()?;
    writer.WriteBytes(&buf).ok()?;
    writer.StoreAsync().ok()?.join().ok()?;
    writer.FlushAsync().ok()?.join().ok()?;
    let _ = writer.DetachStream();
    stream.Seek(0).ok()?;
    PdfDocument::LoadFromStreamAsync(&stream).and_then(|op| op.join()).ok()
}

/// Zero-dependency PKZIP Central Directory reader. Lists entries, uncompressed sizes, and total counts.
/// Returns `None` on malformed or corrupt archives so the caller can fall back cleanly.
fn try_inspect_zip(path: &Path) -> Option<PeekKind> {
    let mut f = std::fs::File::open(path).ok()?;
    let file_len = f.metadata().ok()?.len();
    if file_len < 22 {
        return None;
    }

    // Scan tail for End of Central Directory record (PK\x05\x06).
    let tail_len = file_len.min(22 + 65_535) as usize;
    let tail_start = file_len - tail_len as u64;
    f.seek(SeekFrom::Start(tail_start)).ok()?;
    let mut tail = vec![0u8; tail_len];
    f.read_exact(&mut tail).ok()?;

    let mut eocd_pos = None;
    for pos in (0..=tail.len() - 22).rev() {
        if tail[pos..pos + 4] == [0x50, 0x4B, 0x05, 0x06] {
            let comment_len = u16::from_le_bytes([tail[pos + 20], tail[pos + 21]]) as usize;
            if pos + 22 + comment_len == tail.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let eocd_pos = eocd_pos?;
    let eocd = &tail[eocd_pos..];
    let mut total_entries = u16::from_le_bytes([eocd[10], eocd[11]]) as u64;
    let mut cd_size = u32::from_le_bytes([eocd[12], eocd[13], eocd[14], eocd[15]]) as u64;
    let mut cd_offset = u32::from_le_bytes([eocd[16], eocd[17], eocd[18], eocd[19]]) as u64;

    // Handle ZIP64 End of Central Directory Locator (PK\x06\x07) immediately preceding EOCD.
    if (total_entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF) && eocd_pos >= 20 {
        let loc = &tail[eocd_pos - 20..eocd_pos];
        if loc[0..4] == [0x50, 0x4B, 0x06, 0x07] {
            let z64_off = u64::from_le_bytes(loc[8..16].try_into().ok()?);
            if z64_off.checked_add(56)? <= file_len {
                f.seek(SeekFrom::Start(z64_off)).ok()?;
                let mut z64 = [0u8; 56];
                f.read_exact(&mut z64).ok()?;
                if z64[0..4] == [0x50, 0x4B, 0x06, 0x06] {
                    total_entries = u64::from_le_bytes(z64[32..40].try_into().ok()?);
                    cd_size = u64::from_le_bytes(z64[40..48].try_into().ok()?);
                    cd_offset = u64::from_le_bytes(z64[48..56].try_into().ok()?);
                }
            }
        }
    }

    if cd_offset.checked_add(cd_size)? > file_len {
        return None;
    }
    if total_entries == 0 && cd_size == 0 {
        return Some(PeekKind::Archive { items: Vec::new(), total_items: 0, total_uncompressed: 0 });
    }

    let read_len = cd_size.min(ARCHIVE_MAX_CD_BYTES) as usize;
    f.seek(SeekFrom::Start(cd_offset)).ok()?;
    let mut cd = vec![0u8; read_len];
    f.read_exact(&mut cd).ok()?;

    let mut items: Vec<(String, bool, u64)> = Vec::new();
    let mut off = 0usize;
    let mut parsed = 0usize;
    let mut total_uncompressed = 0u64;

    while off + 46 <= cd.len() && parsed < ARCHIVE_MAX_ENTRIES_WALK {
        if cd[off..off + 4] != [0x50, 0x4B, 0x01, 0x02] {
            if parsed == 0 {
                return None;
            }
            break;
        }
        let mut uncomp = u32::from_le_bytes([cd[off + 24], cd[off + 25], cd[off + 26], cd[off + 27]]) as u64;
        let name_len = u16::from_le_bytes([cd[off + 28], cd[off + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[off + 30], cd[off + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[off + 32], cd[off + 33]]) as usize;
        let next = off.checked_add(46)?.checked_add(name_len)?.checked_add(extra_len)?.checked_add(comment_len)?;
        if next > cd.len() {
            if parsed == 0 {
                return None;
            }
            break;
        }
        if uncomp == 0xFFFF_FFFF && extra_len >= 12 {
            let extra = &cd[off + 46 + name_len..off + 46 + name_len + extra_len];
            if let Some(z64_uncomp) = zip64_extra_uncompressed(extra) {
                uncomp = z64_uncomp;
            }
        }
        let name = String::from_utf8_lossy(&cd[off + 46..off + 46 + name_len]).into_owned();
        let is_dir = name.ends_with('/') || name.ends_with('\\');
        if !is_dir {
            total_uncompressed = total_uncompressed.saturating_add(uncomp);
        }
        if items.len() < ARCHIVE_SCAN_CAP {
            items.push((name, is_dir, if is_dir { 0 } else { uncomp }));
        }
        parsed += 1;
        off = next;
    }

    if total_entries > 0 && parsed == 0 {
        return None;
    }

    items.sort_by_key(|a| a.0.to_ascii_lowercase());
    items.truncate(ARCHIVE_MAX_ITEMS);
    let total_items = (total_entries as usize).max(parsed);
    Some(PeekKind::Archive { items, total_items, total_uncompressed })
}

fn zip64_extra_uncompressed(extra: &[u8]) -> Option<u64> {
    let mut i = 0usize;
    while i + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[i], extra[i + 1]]);
        let sz = u16::from_le_bytes([extra[i + 2], extra[i + 3]]) as usize;
        if i + 4 + sz > extra.len() {
            break;
        }
        if id == 0x0001 && sz >= 8 {
            return Some(u64::from_le_bytes(extra[i + 4..i + 12].try_into().ok()?));
        }
        i += 4 + sz;
    }
    None
}

/// Extract a Shell thumbnail (or file icon fallback) and Shell property metadata via
/// `IShellItemImageFactory` and `IShellItem2`. Runs its own STA COM scope on the worker thread.
fn inspect_shell_preview(path: &str, ext: &str) -> Option<PeekKind> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = inspect_shell_preview_inner(path, ext);
        if com.is_ok() {
            CoUninitialize();
        }
        result
    }
}

unsafe fn inspect_shell_preview_inner(path: &str, ext: &str) -> Option<PeekKind> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let meta = read_shell_metadata(&item);
        let factory: IShellItemImageFactory = item.cast().ok()?;

        let (mut pixels, is_icon) = if let Ok(bmp) = factory.GetImage(SIZE { cx: 640, cy: 640 }, SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT) {
            let p = crate::image::from_hbitmap(bmp);
            let _ = DeleteObject(bmp.into());
            (p?, false)
        } else if let Ok(bmp) = factory.GetImage(SIZE { cx: 128, cy: 128 }, SIIGBF_ICONONLY | SIIGBF_RESIZETOFIT) {
            let p = crate::image::from_hbitmap(bmp);
            let _ = DeleteObject(bmp.into());
            (p?, true)
        } else {
            return None;
        };

        // Some video/shell thumbnail handlers return 32bpp XRGB DIBs with zeroed alpha bytes.
        if pixels.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 0) && pixels.bgra.as_chunks::<4>().0.iter().any(|q| q[0] != 0 || q[1] != 0 || q[2] != 0) {
            for q in pixels.bgra.as_chunks_mut::<4>().0 {
                q[3] = 255;
            }
        }

        let (width, height) = (pixels.w, pixels.h);
        Some(PeekKind::Thumbnail { kind_label: label_for_ext(ext), width, height, pixels, is_icon, meta })
    }
}

unsafe fn read_shell_metadata(item: &IShellItem) -> Vec<String> {
    let mut meta = Vec::new();
    let Ok(i2) = item.cast::<IShellItem2>() else { return meta };
    unsafe {
        let vw = i2.GetUInt32(&PKEY_Video_FrameWidth).ok().filter(|&v| v > 0);
        let vh = i2.GetUInt32(&PKEY_Video_FrameHeight).ok().filter(|&v| v > 0);
        if let (Some(w), Some(h)) = (vw, vh) {
            meta.push(format!("{w} × {h}"));
        } else {
            let iw = i2.GetUInt32(&PKEY_Image_HorizontalSize).ok().filter(|&v| v > 0);
            let ih = i2.GetUInt32(&PKEY_Image_VerticalSize).ok().filter(|&v| v > 0);
            if let (Some(w), Some(h)) = (iw, ih) {
                meta.push(format!("{w} × {h}"));
            }
        }
        if let Ok(dur_100ns) = i2.GetUInt64(&PKEY_Media_Duration) {
            if let Some(s) = format_duration_100ns(dur_100ns) {
                meta.push(s);
            }
        }
        if let Ok(pages) = i2.GetInt32(&PKEY_Document_PageCount) {
            if pages > 0 {
                meta.push(if pages == 1 { "1 page".into() } else { format!("{pages} pages") });
            }
        }
        if let Ok(bps) = i2.GetUInt32(&PKEY_Audio_EncodingBitrate) {
            if bps >= 1000 {
                meta.push(format!("{} kbps", bps / 1000));
            }
        }
        for key in [&PKEY_Music_Artist, &PKEY_Author, &PKEY_Title] {
            if meta.len() >= 4 {
                break;
            }
            if let Ok(raw) = i2.GetString(key) {
                let s = take(raw);
                let trimmed = s.trim();
                if !trimmed.is_empty() && !meta.iter().any(|m| m == trimmed) {
                    meta.push(trimmed.chars().take(60).collect());
                }
            }
        }
    }
    meta
}

fn format_duration_100ns(dur_100ns: u64) -> Option<String> {
    let total_secs = dur_100ns / 10_000_000;
    if total_secs == 0 {
        return None;
    }
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        Some(format!("{h}:{m:02}:{s:02}"))
    } else {
        Some(format!("{m:02}:{s:02}"))
    }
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
    let mut f = std::fs::File::open(p).ok()?;
    let mut buf = vec![0u8; (size as usize).min(TEXT_MAX_BYTES)];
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
    let truncated = size > TEXT_MAX_BYTES as u64 || total_lines > TEXT_MAX_LINES;
    let lines: Vec<String> = all.into_iter().take(TEXT_MAX_LINES).map(|l| l.replace('\t', "    ").chars().take(TEXT_MAX_LINE_CHARS).collect()).collect();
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

    #[test]
    fn inspects_zip_central_directory_and_sizes() {
        let dir = std::env::temp_dir().join(format!("soul-peek-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("alpha.txt");
        let b = dir.join("beta.rs");
        std::fs::write(&a, "hello world").unwrap();
        std::fs::write(&b, "fn main() {}\n").unwrap();
        let zip_path = dir.join("bundle.zip");
        let count = soul_core::shelf::zip_paths(&[a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()], &zip_path).unwrap();
        assert_eq!(count, 2);

        let p = inspect(zip_path.to_str().unwrap()).expect("peek zip");
        assert_eq!(p.name, "bundle.zip");
        match p.kind {
            PeekKind::Archive { items, total_items, total_uncompressed } => {
                assert_eq!(total_items, 2);
                assert_eq!(items.len(), 2);
                assert_eq!(items[0], ("alpha.txt".into(), false, 11));
                assert_eq!(items[1], ("beta.rs".into(), false, 13));
                assert_eq!(total_uncompressed, 24);
            }
            other => panic!("unexpected zip kind: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_zip_falls_back_cleanly() {
        let dir = std::env::temp_dir().join(format!("soul-peek-badzip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("corrupt.zip");
        std::fs::write(&bad, b"PK\x03\x04not a real zip archive at all").unwrap();

        assert!(try_inspect_zip(&bad).is_none());
        let p = inspect(bad.to_str().unwrap()).expect("peek corrupt zip falls back");
        assert!(!matches!(p.kind, PeekKind::Archive { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expanded_text_and_folder_limits() {
        let dir = std::env::temp_dir().join(format!("soul-peek-limits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 220 lines fits well under the 500-line / 256 KiB cap.
        let long_txt = dir.join("long.txt");
        let body_220: String = (1..=220).map(|i| format!("line {i}\n")).collect();
        std::fs::write(&long_txt, &body_220).unwrap();
        let p = inspect(long_txt.to_str().unwrap()).expect("peek 220 lines");
        match p.kind {
            PeekKind::Text { lines, total_lines, truncated, .. } => {
                assert_eq!(total_lines, 220);
                assert_eq!(lines.len(), 220);
                assert!(!truncated);
                assert_eq!(lines[219], "line 220");
            }
            other => panic!("unexpected text kind: {other:?}"),
        }

        // 600 lines caps at 500 lines and sets truncated = true.
        let huge_txt = dir.join("huge.txt");
        let body_600: String = (1..=600).map(|i| format!("row {i}\n")).collect();
        std::fs::write(&huge_txt, &body_600).unwrap();
        let p2 = inspect(huge_txt.to_str().unwrap()).expect("peek 600 lines");
        match p2.kind {
            PeekKind::Text { lines, total_lines, truncated, .. } => {
                assert_eq!(total_lines, 600);
                assert_eq!(lines.len(), TEXT_MAX_LINES);
                assert!(truncated);
            }
            other => panic!("unexpected text kind: {other:?}"),
        }

        // 60+ items in a folder all show up (up to 200 cap).
        let sub = dir.join("many");
        std::fs::create_dir_all(&sub).unwrap();
        for i in 0..65 {
            std::fs::write(sub.join(format!("item-{i:03}.txt")), "x").unwrap();
        }
        let d = inspect(sub.to_str().unwrap()).expect("peek 65-item folder");
        match d.kind {
            PeekKind::Folder { items, total_items } => {
                assert_eq!(total_items, 65);
                assert_eq!(items.len(), 65);
            }
            other => panic!("unexpected folder kind: {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn formats_media_duration() {
        assert_eq!(format_duration_100ns(0), None);
        assert_eq!(format_duration_100ns(125 * 10_000_000), Some("02:05".into()));
        assert_eq!(format_duration_100ns(3661 * 10_000_000), Some("1:01:01".into()));
    }

    #[test]
    fn prefers_active_tab_and_falls_back_to_foreground_frame() {
        use BrowserMatch::*;
        assert_eq!(pick_tab_or_frame_browser(&[ForegroundFrame, ActiveTab]), Some(1));
        assert_eq!(pick_tab_or_frame_browser(&[None, ForegroundFrame]), Some(1));
        assert_eq!(pick_tab_or_frame_browser(&[None, None]), std::option::Option::None);
    }
}
