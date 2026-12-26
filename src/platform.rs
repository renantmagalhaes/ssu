use anyhow::{Context, Result};
use directories::{BaseDirs, UserDirs};
use image::{ImageEncoder, RgbaImage, codecs::png::PngEncoder};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub direct: bool,
    pub directory: PathBuf,
}

impl Default for Settings {
    fn default() -> Self {
        let pictures = UserDirs::new().map(|u| u.picture_dir().unwrap_or(u.home_dir()).to_owned());
        Self {
            direct: false,
            directory: pictures.unwrap_or_default().join("Screenshots"),
        }
    }
}

fn config() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("SSU_CONFIG_DIR") {
        return Ok(PathBuf::from(dir).join("settings.toml"));
    }
    Ok(BaseDirs::new()
        .context("No user config directory")?
        .config_dir()
        .join("ssu/settings.toml"))
}

pub fn filename() -> String {
    chrono::Local::now()
        .format("SSU-%Y-%m-%d_%H-%M-%S-%3f.png")
        .to_string()
}

impl Settings {
    pub fn load() -> Result<Self> {
        match fs::read_to_string(config()?) {
            Ok(s) => Ok(toml::from_str(&s).context("Invalid SSU settings")?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn display_directory(&self) -> PathBuf {
        if let Some(base) = BaseDirs::new()
            && let Ok(relative) = self.directory.strip_prefix(base.home_dir())
        {
            return Path::new("~").join(relative);
        }
        self.directory.clone()
    }

    pub fn store(&self) -> Result<()> {
        let path = config()?;
        fs::create_dir_all(path.parent().unwrap())?;
        let data = toml::to_string_pretty(self)?;
        write_private(&path, true, |out| Ok(out.write_all(data.as_bytes())?))
    }

    pub fn quick_save(&self, image: &RgbaImage) -> Result<PathBuf> {
        fs::create_dir_all(&self.directory)?;
        let path = self.directory.join(filename());
        write_private(&path, false, |out| png(image, out))?;
        Ok(path)
    }
}

// A same-directory temporary file keeps both settings and screenshots
// owner-only on Unix and preserves any previous file if encoding fails.
fn write_private(
    path: &Path,
    overwrite: bool,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    let dir = path.parent().context("Missing destination directory")?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut out = BufWriter::new(temp.as_file_mut());
        write(&mut out)?;
        out.flush()?;
    }
    temp.as_file().sync_all()?;
    if overwrite {
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    Ok(())
}

fn png(image: &RgbaImage, writer: impl Write) -> Result<()> {
    PngEncoder::new(writer).write_image(
        image,
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(())
}

pub fn save_as(image: &RgbaImage, settings: &Settings) -> Result<bool> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Save screenshot")
        .set_file_name(filename())
        .add_filter("PNG image", &["png"]);
    if settings.directory.is_dir() {
        dialog = dialog.set_directory(&settings.directory);
    }
    let Some(path) = dialog.save_file() else {
        return Ok(false);
    };
    // Never silently change the target after the portal's overwrite confirmation.
    write_private(&path, true, |out| png(image, out))?;
    Ok(true)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    Region,
    Fullscreen,
    Window,
}

pub struct Capture {
    pub image: RgbaImage,
    pub window_region: bool,
}

#[cfg(unix)]
mod capture;
#[cfg(unix)]
pub fn capture(mode: CaptureMode, allow_window_region: bool) -> Result<Option<Capture>> {
    capture::capture(mode, allow_window_region)?
        .map(|raw| {
            Ok(Capture {
                image: image::load_from_memory(&raw.data)
                    .context("Reading screenshot")?
                    .into_rgba8(),
                window_region: raw.window_region,
            })
        })
        .transpose()
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{capture, copy, listen};

#[cfg(unix)]
pub fn copy(image: &RgbaImage) -> Result<()> {
    use anyhow::ensure;
    use std::process::{Command, Stdio};
    let mut bytes = Vec::new();
    png(image, &mut bytes)?;
    // wl-copy forks to keep serving the PNG after the editor exits.
    let mut child = Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::piped())
        .spawn()
        .context("Starting wl-copy")?;
    let written = child.stdin.take().unwrap().write_all(&bytes);
    let status = child.wait()?;
    written?;
    ensure!(status.success(), "wl-copy failed ({status})");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_save_or_name_collision_preserves_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        fs::write(&path, b"existing").unwrap();
        assert!(
            write_private(&path, true, |out| {
                out.write_all(b"partial")?;
                anyhow::bail!("write failed")
            })
            .is_err()
        );
        assert!(write_private(&path, false, |out| Ok(out.write_all(b"new")?)).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"existing");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }
}
