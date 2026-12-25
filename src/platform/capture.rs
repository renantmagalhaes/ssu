use anyhow::{Context, Result, bail, ensure};
use ashpd::desktop::{
    ResponseError,
    screenshot::{AvailableTargets, ScreenshotOptions, ScreenshotProxy},
};
use std::{
    env,
    ffi::OsString,
    fs,
    os::unix::ffi::OsStringExt,
    path::PathBuf,
    process::{Command, Stdio},
};
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_registry};

mod window;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    Region,
    Fullscreen,
    Window,
}

pub fn capture(mode: CaptureMode) -> Result<Option<Vec<u8>>> {
    if mode == CaptureMode::Window {
        return capture_window();
    }
    if supports_direct(mode) {
        return direct(mode);
    }
    pollster::block_on(portal(mode)).context(
        "Desktop capture failed. Check your XDG Screenshot portal and screenshot permissions",
    )
}

fn capture_window() -> Result<Option<Vec<u8>>> {
    if supports_direct(CaptureMode::Window) {
        match window::capture() {
            Ok(window::Direct::Captured(data)) => return Ok(Some(data)),
            Ok(window::Direct::NoWindow) => {
                let message = "No window found under the pointer.";
                notify(message);
                bail!(message);
            }
            Ok(window::Direct::Unavailable) => {}
            Err(error) => {
                notify("Failed to capture window screenshot.");
                return Err(error);
            }
        }
    }
    let result = pollster::block_on(portal(CaptureMode::Window)).context(
        "Window capture failed. Check your desktop's screenshot portal and screenshot permissions",
    );
    if result.is_err() {
        notify("Window capture failed.");
    }
    result
}

fn notify(message: &str) {
    // Never delay exit while a desktop notification service starts or times out.
    let _ = Command::new("notify-send")
        .args(["--app-name=Screenshot", "Window Screenshot", message])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

// Check the protocols the compositor actually exposes. Desktop names are
// unreliable, especially in nested sessions and on multi-desktop installs.
#[derive(Default)]
struct Protocols {
    screencopy: bool,
    image_copy: bool,
    output_source: bool,
    toplevel_list: bool,
    toplevel_source: bool,
    layer_shell: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Protocols {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { interface, .. } = event {
            match interface.as_str() {
                "zwlr_screencopy_manager_v1" => state.screencopy = true,
                "ext_image_copy_capture_manager_v1" => state.image_copy = true,
                "ext_output_image_capture_source_manager_v1" => state.output_source = true,
                "ext_foreign_toplevel_list_v1" => state.toplevel_list = true,
                "ext_foreign_toplevel_image_capture_source_manager_v1" => {
                    state.toplevel_source = true
                }
                "zwlr_layer_shell_v1" => state.layer_shell = true,
                _ => {}
            }
        }
    }
}

impl Protocols {
    fn supports(&self, mode: CaptureMode, modern_grim: bool) -> bool {
        if mode == CaptureMode::Window {
            return modern_grim && self.image_copy && self.toplevel_list && self.toplevel_source;
        }
        let output = self.screencopy || (modern_grim && self.image_copy && self.output_source);
        output && (mode != CaptureMode::Region || self.layer_shell)
    }
}

// grim 1.5 introduced both ext-image-copy and per-window capture (-T).
// A system install may have an older grim than the AppImage.
fn modern_grim() -> bool {
    Command::new("grim").arg("-h").output().is_ok_and(|out| {
        [&out.stdout, &out.stderr].iter().any(|bytes| {
            String::from_utf8_lossy(bytes)
                .split_whitespace()
                .any(|word| word == "-T")
        })
    })
}

fn supports_direct(mode: CaptureMode) -> bool {
    let path = env::var_os("PATH").unwrap_or_default();
    let installed = |name: &str| env::split_paths(&path).any(|dir| dir.join(name).is_file());
    if !installed("grim")
        || (mode == CaptureMode::Region && !installed("slurp"))
        || (mode == CaptureMode::Window && !installed("mmsg"))
        || env::var_os("WAYLAND_SOCKET").is_some()
    {
        return false;
    }
    let Ok(connection) = Connection::connect_to_env() else {
        return false;
    };
    let mut queue = connection.new_event_queue();
    let _registry = connection.display().get_registry(&queue.handle(), ());
    let mut protocols = Protocols::default();
    if queue.roundtrip(&mut protocols).is_err() || !protocols.supports(mode, true) {
        return false;
    }
    protocols.supports(mode, false) || modern_grim()
}

#[derive(Debug, PartialEq, Eq)]
enum PortalWindowTarget {
    Active,
    Picker,
}

fn window_target(targets: AvailableTargets) -> Option<PortalWindowTarget> {
    if targets.contains(AvailableTargets::ACTIVE_WINDOW) {
        Some(PortalWindowTarget::Active)
    } else if targets.contains(AvailableTargets::WINDOW) {
        Some(PortalWindowTarget::Picker)
    } else {
        None
    }
}

async fn portal(mode: CaptureMode) -> Result<Option<Vec<u8>>> {
    let proxy = ScreenshotProxy::new().await?;
    let mut options = ScreenshotOptions::default();
    match mode {
        CaptureMode::Region | CaptureMode::Fullscreen => {
            let target = if mode == CaptureMode::Fullscreen {
                AvailableTargets::SCREEN
            } else {
                AvailableTargets::AREA
            };
            // Keep consent interactive even for fullscreen. Older portals without
            // target selection let the user choose the whole screen in their picker.
            options = options.set_interactive(true);
            if proxy.version() >= 3 && proxy.available_targets().await?.contains(target) {
                options = options.set_target(target);
            }
        }
        CaptureMode::Window => {
            ensure!(
                proxy.version() >= 3,
                "The desktop screenshot portal is too old to capture a window. Use region capture instead"
            );
            let targets = proxy
                .available_targets()
                .await
                .context("Querying desktop screenshot targets")?;
            match window_target(targets) {
                Some(PortalWindowTarget::Active) => {
                    options = options
                        .set_interactive(false)
                        .set_target(AvailableTargets::ACTIVE_WINDOW);
                }
                Some(PortalWindowTarget::Picker) => {
                    options = options
                        .set_interactive(true)
                        .set_target(AvailableTargets::WINDOW);
                }
                None => bail!(
                    "The desktop screenshot portal does not support capturing a window. Use region capture instead"
                ),
            }
        }
    }
    let screenshot = match proxy
        .screenshot(None, options)
        .await
        .and_then(|request| request.response())
    {
        Ok(screenshot) => screenshot,
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    // The desktop owns this file. Never delete or overwrite a portal URI.
    let path = local_file(screenshot.uri().as_str())?;
    Ok(Some(
        fs::read(path).context("Reading the desktop screenshot")?,
    ))
}

fn local_file(uri: &str) -> Result<PathBuf> {
    let raw = uri
        .strip_prefix("file://")
        .context("Expected a local screenshot file")?;
    let raw = raw.strip_prefix("localhost").unwrap_or(raw);
    ensure!(
        raw.starts_with('/') && !raw.contains(['?', '#']),
        "Invalid local screenshot URI"
    );
    let bytes = percent_encoding::percent_decode_str(raw).collect::<Vec<_>>();
    Ok(PathBuf::from(OsString::from_vec(bytes)))
}

fn direct(mode: CaptureMode) -> Result<Option<Vec<u8>>> {
    debug_assert_ne!(mode, CaptureMode::Window);
    let mut grim = Command::new("grim");
    if mode == CaptureMode::Region {
        let selection = Command::new("slurp").output().context("Starting slurp")?;
        if !selection.status.success() {
            if selection.stderr.is_empty()
                || String::from_utf8_lossy(&selection.stderr).contains("selection cancelled")
            {
                return Ok(None);
            }
            bail!("slurp: {}", String::from_utf8_lossy(&selection.stderr));
        }
        grim.arg("-g")
            .arg(std::str::from_utf8(&selection.stdout)?.trim());
    }
    let out = grim
        .args(["-l", "1", "-"])
        .output()
        .context("Starting grim")?;
    ensure!(
        out.status.success(),
        "grim: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(Some(out.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_capture_checks_both_helper_and_compositor() {
        use CaptureMode::*;
        let mut protocols = Protocols::default();
        assert!(!protocols.supports(Fullscreen, true));
        protocols.image_copy = true;
        assert!(!protocols.supports(Fullscreen, true));
        protocols.output_source = true;
        assert!(protocols.supports(Fullscreen, true));
        assert!(!protocols.supports(Fullscreen, false));
        assert!(!protocols.supports(Region, true));
        protocols.layer_shell = true;
        assert!(protocols.supports(Region, true));
        assert!(!protocols.supports(Region, false));
        protocols.screencopy = true;
        assert!(protocols.supports(Region, false));
        assert!(!protocols.supports(Window, true));
        protocols.toplevel_list = true;
        assert!(!protocols.supports(Window, true));
        protocols.toplevel_source = true;
        assert!(protocols.supports(Window, true));
        assert!(!protocols.supports(Window, false));
        protocols.image_copy = false;
        assert!(!protocols.supports(Window, true));
    }

    #[test]
    fn portal_window_target_prefers_active_window_then_picker() {
        assert_eq!(
            window_target(AvailableTargets::ACTIVE_WINDOW | AvailableTargets::WINDOW),
            Some(PortalWindowTarget::Active)
        );
        assert_eq!(
            window_target(AvailableTargets::WINDOW | AvailableTargets::SCREEN),
            Some(PortalWindowTarget::Picker)
        );
        assert_eq!(
            window_target(AvailableTargets::AREA | AvailableTargets::SCREEN),
            None
        );
    }

    #[test]
    fn portal_paths_decode_local_files_only() {
        for uri in [
            "file:///Pictures/Shot%20%231.png",
            "file://localhost/Pictures/Shot%20%231.png",
        ] {
            assert_eq!(
                local_file(uri).unwrap(),
                PathBuf::from("/Pictures/Shot #1.png")
            );
        }
        for uri in [
            "https://example.org/a.png",
            "file://server/share/image.png",
            "relative.png",
        ] {
            assert!(local_file(uri).is_err());
        }
    }
}
