//! Local OCR via Tesseract's C ABI. Loading on demand keeps the editor usable
//! without OCR packages and avoids depending on a matching command-line tool.
use anyhow::{Result, ensure};
use eframe::egui::{Rect, pos2, vec2};
use image::RgbImage;
use libloading::Library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::PathBuf,
};

#[cfg(unix)]
fn load_library() -> Result<Library, libloading::Error> {
    if let Some(path) = std::env::var_os("SSU_LIBRARY_DIR")
        .map(|dir| PathBuf::from(dir).join("libtesseract.so.5"))
        .filter(|path| path.is_file())
        && let Ok(library) = unsafe { Library::new(&path) }
    {
        return Ok(library);
    }
    unsafe { Library::new("libtesseract.so.5") }
}

#[cfg(windows)]
fn tesseract_dir() -> PathBuf {
    std::env::var_os("SSU_LIBRARY_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into()),
            )
            .join("Tesseract-OCR")
        })
}

#[cfg(windows)]
fn load_library() -> Result<Library, libloading::Error> {
    use libloading::os::windows as win;
    let dir = tesseract_dir();
    let path = ["libtesseract-5.dll", "tesseract55.dll", "tesseract54.dll"]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| dir.join("libtesseract-5.dll"));
    // Load dependencies from the installation and System32, never the working directory.
    unsafe {
        win::Library::load_with_flags(
            path,
            win::LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | win::LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .map(Into::into)
    }
}

pub fn detect(image: &RgbImage) -> Result<Vec<Rect>> {
    let languages = std::env::var("SSU_OCR_LANGUAGES").unwrap_or_default();
    let languages = languages.trim();
    let lang = CString::new(if languages.is_empty() {
        "eng"
    } else {
        languages
    })?;
    detect_with(image, &lang)
}

pub(crate) fn detect_with(image: &RgbImage, lang: &CStr) -> Result<Vec<Rect>> {
    type Api = *mut c_void;
    let (w, h) = image.dimensions();
    ensure!(
        w > 0 && h > 0 && w <= i32::MAX as u32 / 3 && h <= i32::MAX as u32,
        "Invalid OCR dimensions"
    );
    #[cfg(windows)]
    let data_dir = Some(CString::new(
        std::env::var_os("TESSDATA_PREFIX")
            .map(PathBuf::from)
            .unwrap_or_else(|| tesseract_dir().join("tessdata"))
            .to_string_lossy()
            .as_bytes(),
    )?);
    #[cfg(unix)]
    let data_dir: Option<CString> = None;
    // SAFETY: resolve the v5 C API before allocating. The library and packed
    // RGB buffer live through recognition. Both C allocations are released
    // with Tesseract's own destructors before unloading the library.
    let text = unsafe {
        // OpenMP worker threads can outlive a call. Keep their code loaded.
        // Prefer the AppImage's bundled library and resolve its dependencies
        // privately through its $ORIGIN RUNPATH.
        static LIB: std::sync::OnceLock<Result<Library, libloading::Error>> =
            std::sync::OnceLock::new();
        let lib = LIB
            .get_or_init(load_library)
            .as_ref()
            .map_err(|e| anyhow::anyhow!("Cannot load OCR engine: {e}"))?;
        let create = lib.get::<unsafe extern "C" fn() -> Api>(b"TessBaseAPICreate")?;
        let delete = lib.get::<unsafe extern "C" fn(Api)>(b"TessBaseAPIDelete")?;
        let init = lib.get::<unsafe extern "C" fn(Api, *const c_char, *const c_char) -> c_int>(
            b"TessBaseAPIInit3",
        )?;
        let mode = lib.get::<unsafe extern "C" fn(Api, c_int)>(b"TessBaseAPISetPageSegMode")?;
        let set = lib.get::<unsafe extern "C" fn(Api, *const u8, c_int, c_int, c_int, c_int)>(
            b"TessBaseAPISetImage",
        )?;
        let get =
            lib.get::<unsafe extern "C" fn(Api, c_int) -> *mut c_char>(b"TessBaseAPIGetTsvText")?;
        let free = lib.get::<unsafe extern "C" fn(*mut c_char)>(b"TessDeleteText")?;
        let api = create();
        ensure!(!api.is_null(), "Cannot allocate OCR engine");
        if init(
            api,
            data_dir
                .as_ref()
                .map_or(std::ptr::null(), |dir| dir.as_ptr()),
            lang.as_ptr(),
        ) != 0
        {
            delete(api);
            anyhow::bail!("Cannot load OCR language data");
        }
        mode(api, 11); // PSM_SPARSE_TEXT
        set(api, image.as_ptr(), w as i32, h as i32, 3, w as i32 * 3);
        let raw = get(api, 0);
        delete(api);
        ensure!(!raw.is_null(), "Text detection failed");
        let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
        free(raw);
        text
    };
    Ok(lines(&text))
}

fn lines(tsv: &str) -> Vec<Rect> {
    tsv.lines()
        .filter_map(|row| {
            let mut columns = row.split('\t');
            if columns.next()? != "4" {
                return None;
            } // text line
            let mut values = columns
                .skip(5)
                .take(4)
                .map(|s| s.parse::<u32>().ok().map(|n| n as f32));
            let origin = pos2(values.next()??, values.next()??);
            let size = vec2(values.next()??, values.next()??);
            Some(Rect::from_min_size(origin, size).expand(4.0))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choose_lines_without_duplicating_words() {
        let regions = lines(
            "4\t1\t1\t1\t1\t0\t10\t15\t50\t20\t-1\t\n5\t1\t1\t1\t1\t1\t10\t15\t30\t20\t95\tTest",
        );
        assert_eq!(regions, [Rect::from_min_max(pos2(6., 11.), pos2(64., 39.))]);
    }
}
