use anyhow::{Context, Result, ensure};
use ashpd::desktop::{
    ResponseError,
    screenshot::{AvailableTargets, ScreenshotOptions, ScreenshotProxy},
};
use std::{env, ffi::OsString, fs, os::unix::ffi::OsStringExt, path::PathBuf, process::Command};
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_registry};

pub fn capture(fullscreen: bool) -> Result<Option<Vec<u8>>> {
    if supports_direct(fullscreen) {
        return direct(fullscreen);
    }
    pollster::block_on(portal(fullscreen)).context(
        "Desktop capture failed. Check your XDG Screenshot portal and screenshot permissions",
    )
}

// Check the protocols the compositor actually exposes. Desktop names are
// unreliable, especially in nested sessions and on multi-desktop installs.
#[derive(Default)]
struct Protocols {
    screencopy: bool,
    image_copy: bool,
    output_source: bool,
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
                "zwlr_layer_shell_v1" => state.layer_shell = true,
                _ => {}
            }
        }
    }
}

impl Protocols {
    fn supports(&self, fullscreen: bool) -> bool {
        (self.screencopy || (self.image_copy && self.output_source))
            && (fullscreen || self.layer_shell)
    }
}

fn supports_direct(fullscreen: bool) -> bool {
    let path = env::var_os("PATH").unwrap_or_default();
    let installed = |name: &str| env::split_paths(&path).any(|dir| dir.join(name).is_file());
    if !installed("grim")
        || (!fullscreen && !installed("slurp"))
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
    queue.roundtrip(&mut protocols).is_ok() && protocols.supports(fullscreen)
}

async fn portal(fullscreen: bool) -> Result<Option<Vec<u8>>> {
    let proxy = ScreenshotProxy::new().await?;
    let target = if fullscreen {
        AvailableTargets::SCREEN
    } else {
        AvailableTargets::AREA
    };
    // Keep consent interactive even for fullscreen. Older portals without
    // target selection let the user choose the whole screen in their picker.
    let mut options = ScreenshotOptions::default().set_interactive(true);
    if proxy.version() >= 3 && proxy.available_targets().await?.contains(target) {
        options = options.set_target(target);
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

fn direct(fullscreen: bool) -> Result<Option<Vec<u8>>> {
    let mut grim = Command::new("grim");
    if !fullscreen {
        let selection = Command::new("slurp").output().context("Starting slurp")?;
        if !selection.status.success() {
            if selection.stderr.is_empty()
                || String::from_utf8_lossy(&selection.stderr).contains("selection cancelled")
            {
                return Ok(None);
            }
            anyhow::bail!("slurp: {}", String::from_utf8_lossy(&selection.stderr));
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
    fn direct_capture_needs_a_complete_protocol_and_a_region_picker() {
        let mut protocols = Protocols::default();
        assert!(!protocols.supports(true));
        protocols.image_copy = true;
        assert!(!protocols.supports(true));
        protocols.output_source = true;
        assert!(protocols.supports(true));
        assert!(!protocols.supports(false));
        protocols.layer_shell = true;
        assert!(protocols.supports(false));
        protocols.image_copy = false;
        assert!(!protocols.supports(false));
        protocols.screencopy = true;
        assert!(protocols.supports(false));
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
