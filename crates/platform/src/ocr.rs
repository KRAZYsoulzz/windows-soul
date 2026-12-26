//! Native offline OCR powered by `Windows.Media.Ocr.OcrEngine` — zero external tools.
use std::path::Path;
use windows::core::HSTRING;
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::{FileAccessMode, StorageFile};

/// Extract all recognized text from a local PNG/JPG/BMP image file using Windows' built-in OCR engine.
pub fn recognize_file(path: &Path) -> Result<String, String> {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let clean = abs.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| e.message())?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&clean))
        .and_then(|op| op.join())
        .map_err(|e| e.message())?;
    let stream = file.OpenAsync(FileAccessMode::Read).and_then(|op| op.join()).map_err(|e| e.message())?;
    let decoder = BitmapDecoder::CreateAsync(&stream).and_then(|op| op.join()).map_err(|e| e.message())?;
    let bitmap = decoder.GetSoftwareBitmapAsync().and_then(|op| op.join()).map_err(|e| e.message())?;
    let res = engine.RecognizeAsync(&bitmap).and_then(|op| op.join()).map_err(|e| e.message())?;
    let mut lines = vec![];
    if let Ok(list) = res.Lines() {
        for line in list {
            if let Ok(t) = line.Text() {
                let s = t.to_string();
                if !s.trim().is_empty() {
                    lines.push(s);
                }
            }
        }
    }
    if lines.is_empty() {
        let text = res.Text().map(|s| s.to_string()).unwrap_or_default();
        Ok(text.trim().to_string())
    } else {
        Ok(lines.join("\n"))
    }
}
