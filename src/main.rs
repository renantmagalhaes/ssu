mod app;
mod document;
mod ocr;
mod platform;
mod render;

use anyhow::{Context, Result};
use clap::Parser;
use image::RgbaImage;
use std::{io::Read, path::PathBuf};

#[derive(Parser)]
#[command(
    version,
    about = "Capture a region, window or screen and annotate it in SSU"
)]
struct Args {
    /// Capture all outputs without a selection
    #[arg(long, group = "source")]
    fullscreen: bool,
    /// Capture the window under the pointer
    #[arg(long, group = "source")]
    window: bool,
    /// Edit an existing PNG, JPEG or WebP
    #[arg(long, group = "source")]
    edit: Option<PathBuf>,
    /// Read an image from standard input
    #[arg(long, group = "source")]
    stdin: bool,
    /// Wait this many seconds before capture
    #[arg(long, default_value_t = 0)]
    delay: u64,
    /// Skip the editor and copy as PNG
    #[arg(long, group = "output")]
    copy: bool,
    /// Skip the editor and save in the configured folder
    #[arg(long, group = "output")]
    save: bool,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let mode = if args.fullscreen {
        platform::CaptureMode::Fullscreen
    } else if args.window {
        platform::CaptureMode::Window
    } else {
        platform::CaptureMode::Region
    };
    let settings = platform::Settings::load()?;
    std::thread::sleep(std::time::Duration::from_secs(args.delay));
    let mut image: RgbaImage = if let Some(path) = args.edit {
        image::open(&path).with_context(|| format!("Opening {}", path.display()))?
    } else {
        let data = if args.stdin {
            let mut data = Vec::new();
            std::io::stdin().read_to_end(&mut data)?;
            data
        } else if let Some(data) = platform::capture(mode)? {
            data
        } else {
            return Ok(());
        };
        image::load_from_memory(&data).context("Reading screenshot")?
    }
    .into_rgba8();
    // Discard invisible RGB data before OCR, filters or export can expose it.
    for pixel in image.pixels_mut() {
        if pixel[3] == 0 {
            pixel.0 = [0; 4];
        }
    }
    if args.copy {
        platform::copy(&image)?;
    } else if args.save {
        println!("{}", settings.quick_save(&image)?.display());
    } else {
        app::open(image, settings)?;
    }
    Ok(())
}
