#![cfg_attr(windows, windows_subsystem = "windows")]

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
    /// Run in the notification area and handle Print Screen
    #[cfg(windows)]
    #[arg(long, exclusive = true)]
    listen: bool,
    /// Capture all outputs without a selection
    #[arg(long, group = "source")]
    fullscreen: bool,
    /// Capture the window under the pointer
    #[arg(long, group = "source")]
    window: bool,
    /// Allow --window with --copy or --save to include overlapping windows if isolation fails
    #[arg(long, requires = "window", conflicts_with_all = ["fullscreen", "edit", "stdin"])]
    allow_window_region: bool,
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

impl Args {
    fn window_region_allowed(&self) -> bool {
        self.allow_window_region || !(self.copy || self.save)
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    #[cfg(windows)]
    {
        let interactive = !(args.stdin || args.save || args.copy);
        let result = run(args);
        if interactive && let Err(error) = &result {
            rfd::MessageDialog::new()
                .set_title("SSU")
                .set_level(rfd::MessageLevel::Error)
                .set_description(format!("{error:#}"))
                .show();
        }
        result
    }
    #[cfg(unix)]
    run(args)
}

fn run(args: Args) -> Result<()> {
    #[cfg(windows)]
    if args.listen {
        return platform::listen();
    }
    let mode = if args.fullscreen {
        platform::CaptureMode::Fullscreen
    } else if args.window {
        platform::CaptureMode::Window
    } else {
        platform::CaptureMode::Region
    };
    let allow_window_region = args.window_region_allowed();
    let settings = platform::Settings::load()?;
    std::thread::sleep(std::time::Duration::from_secs(args.delay));
    let mut window_region = false;
    let mut image: RgbaImage = if let Some(path) = args.edit {
        image::open(&path)
            .with_context(|| format!("Opening {}", path.display()))?
            .into_rgba8()
    } else if args.stdin {
        let mut data = Vec::new();
        std::io::stdin().read_to_end(&mut data)?;
        image::load_from_memory(&data)
            .context("Reading screenshot")?
            .into_rgba8()
    } else if let Some(capture) = platform::capture(mode, allow_window_region)? {
        window_region = capture.window_region;
        capture.image
    } else {
        return Ok(());
    };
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
        app::open(image, settings, window_region)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_region_requires_review_or_explicit_opt_in() {
        assert!(Args::parse_from(["ssu", "--window"]).window_region_allowed());
        for output in ["--copy", "--save"] {
            assert!(!Args::parse_from(["ssu", "--window", output]).window_region_allowed());
            assert!(
                Args::parse_from(["ssu", "--window", output, "--allow-window-region"])
                    .window_region_allowed()
            );
        }
        assert!(Args::try_parse_from(["ssu", "--allow-window-region"]).is_err());
        assert!(Args::try_parse_from(["ssu", "--fullscreen", "--allow-window-region"]).is_err());
    }
}
