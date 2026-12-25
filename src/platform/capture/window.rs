use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) enum Direct {
    Captured(Vec<u8>),
    Unavailable,
    NoWindow,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Client {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    foreign_toplevel_id: Option<String>,
    #[serde(default)]
    monitor: Option<String>,
    #[serde(default)]
    tags: Option<Vec<i64>>,
    #[serde(default)]
    tag: Option<i64>,
    #[serde(default)]
    is_minimized: bool,
    #[serde(default)]
    is_swallowedby: bool,
    #[serde(default)]
    is_visible: Option<bool>,
    #[serde(default)]
    is_fullscreen: bool,
    #[serde(default)]
    is_fakefullscreen: bool,
    #[serde(default)]
    is_floating: bool,
    #[serde(default)]
    is_scratchpad: bool,
    #[serde(default)]
    is_namedscratchpad: bool,
    #[serde(default)]
    is_focused: bool,
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct Position {
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
struct ClientsPayload {
    #[serde(default)]
    clients: Vec<Client>,
}

#[derive(Debug, Deserialize)]
struct Monitor {
    name: Option<String>,
    #[serde(default)]
    active_tags: Vec<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct MonitorsPayload {
    #[serde(default)]
    monitors: Vec<Monitor>,
}

struct Mmsg {
    signature: Option<PathBuf>,
}

impl Mmsg {
    fn discover() -> Option<Self> {
        if let Some(signature) = env::var_os("MANGO_INSTANCE_SIGNATURE")
            && !signature.is_empty()
            && Path::new(&signature).exists()
        {
            return Some(Self { signature: None });
        }
        let signature = discover_signature()?;
        Some(Self {
            signature: Some(signature),
        })
    }

    fn query(&self, what: &str) -> Option<Value> {
        let mut command = Command::new("mmsg");
        command.args(["get", what]);
        if let Some(signature) = &self.signature {
            command.env("MANGO_INSTANCE_SIGNATURE", signature);
        }
        let output = command.output().ok()?;
        if !output.status.success() {
            return None;
        }
        serde_json::from_slice(&output.stdout).ok()
    }
}

fn discover_signature() -> Option<PathBuf> {
    let runtime = PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?);
    let uid = fs::metadata("/proc/self").ok()?.uid();
    let output = Command::new("pgrep")
        .args(["-u", &uid.to_string(), "-x", "mango"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok())
        .map(str::trim)
        .filter(|pid| !pid.is_empty())
        .map(|pid| runtime.join(format!("mango-{pid}.sock")))
        .find(|path| path.exists())
}

pub(super) fn capture() -> Result<Direct> {
    let Some(mmsg) = Mmsg::discover() else {
        return Ok(Direct::Unavailable);
    };
    let Some(value) = mmsg.query("all-clients") else {
        return Ok(Direct::Unavailable);
    };
    let Ok(clients) = serde_json::from_value::<ClientsPayload>(value) else {
        return Ok(Direct::Unavailable);
    };
    let cursor = mmsg
        .query("cursorpos")
        .and_then(|value| serde_json::from_value::<Position>(value).ok());
    let monitors = mmsg
        .query("all-monitors")
        .and_then(|value| serde_json::from_value::<MonitorsPayload>(value).ok())
        .unwrap_or_default();
    let focused = mmsg
        .query("focusing-client")
        .and_then(|value| serde_json::from_value::<Client>(value).ok());
    let Some(client) = choose_client(
        cursor.as_ref(),
        &clients.clients,
        &monitors.monitors,
        focused.as_ref(),
    ) else {
        return Ok(Direct::NoWindow);
    };
    Ok(Direct::Captured(capture_client(client)?))
}

fn active_tags(monitors: &[Monitor]) -> HashMap<String, HashSet<i64>> {
    let mut map = HashMap::new();
    for monitor in monitors {
        if let Some(name) = &monitor.name {
            map.insert(name.clone(), monitor.active_tags.iter().copied().collect());
        }
    }
    map
}

fn is_client_visible(client: &Client, active: &HashMap<String, HashSet<i64>>) -> bool {
    if client.is_minimized || client.is_swallowedby {
        return false;
    }
    if client.width.unwrap_or(0.) <= 0. || client.height.unwrap_or(0.) <= 0. {
        return false;
    }
    if let Some(visible) = client.is_visible {
        return visible;
    }
    let active = active.get(client.monitor.as_deref().unwrap_or(""));
    if let Some(tags) = &client.tags {
        return tags
            .iter()
            .any(|tag| active.is_some_and(|active| active.contains(tag)));
    }
    if let Some(tag) = client.tag {
        return active.is_some_and(|active| active.contains(&tag));
    }
    true
}

fn point_in_client(cx: f64, cy: f64, client: &Client, pad: f64) -> bool {
    let (Some(x), Some(y), Some(width), Some(height)) =
        (client.x, client.y, client.width, client.height)
    else {
        return false;
    };
    (x - pad) <= cx && cx < (x + width + pad) && (y - pad) <= cy && cy < (y + height + pad)
}

fn rank(client: &Client, focused_id: Option<i64>) -> (bool, bool, bool, f64) {
    let fullscreen = client.is_fullscreen || client.is_fakefullscreen;
    let floating = client.is_floating || client.is_scratchpad || client.is_namedscratchpad;
    let focused = client.is_focused || focused_id.is_some_and(|id| client.id == Some(id));
    let area = client.width.unwrap_or(0.) * client.height.unwrap_or(0.);
    (fullscreen, floating, focused, -area)
}

fn choose_client<'a>(
    cursor: Option<&Position>,
    clients: &'a [Client],
    monitors: &[Monitor],
    focused: Option<&'a Client>,
) -> Option<&'a Client> {
    let active = active_tags(monitors);
    let focused_visible = focused.filter(|client| is_client_visible(client, &active));
    let Some(cursor) = cursor else {
        return focused_visible;
    };
    let (Some(cx), Some(cy)) = (cursor.x, cursor.y) else {
        return focused_visible;
    };
    let visible: Vec<&Client> = clients
        .iter()
        .filter(|client| is_client_visible(client, &active))
        .collect();
    let mut matches: Vec<&Client> = visible
        .iter()
        .copied()
        .filter(|client| point_in_client(cx, cy, client, 0.))
        .collect();
    if matches.is_empty() {
        matches = visible
            .iter()
            .copied()
            .filter(|client| point_in_client(cx, cy, client, 6.))
            .collect();
    }
    let focused_id = focused.and_then(|client| client.id);
    let mut best: Option<&Client> = None;
    for client in matches {
        if best.is_none_or(|current| rank(client, focused_id) > rank(current, focused_id)) {
            best = Some(client);
        }
    }
    best
}

fn geometry(client: &Client) -> Option<String> {
    let (Some(x), Some(y), Some(width), Some(height)) =
        (client.x, client.y, client.width, client.height)
    else {
        return None;
    };
    if !(x.is_finite() && y.is_finite() && width.is_finite() && height.is_finite())
        || width <= 0.
        || height <= 0.
    {
        return None;
    }
    let x = x.round() as i64;
    let y = y.round() as i64;
    let width = width.round() as i64;
    let height = height.round() as i64;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(format!("{x},{y} {width}x{height}"))
}

fn capture_client(client: &Client) -> Result<Vec<u8>> {
    let mut errors = Vec::new();
    if let Some(identifier) = client
        .foreign_toplevel_id
        .as_deref()
        .map(str::trim)
        .filter(|identifier| !identifier.is_empty())
    {
        match grim(&["-T", identifier, "-l", "1", "-"]) {
            Ok(data) => return Ok(data),
            Err(error) => errors.push(format!("{error:#}")),
        }
    }
    if let Some(geometry) = geometry(client) {
        match grim(&["-g", &geometry, "-l", "1", "-"]) {
            Ok(data) => return Ok(data),
            Err(error) => errors.push(format!("{error:#}")),
        }
    }
    if errors.is_empty() {
        bail!("Window has no capture geometry");
    }
    bail!("Failed to capture window screenshot: {}", errors.join("; "))
}

fn grim(args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("grim")
        .args(args)
        .output()
        .context("Starting grim")?;
    ensure!(
        output.status.success(),
        "grim failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    ensure!(!output.stdout.is_empty(), "grim produced an empty image");
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(id: i64, x: f64, y: f64, width: f64, height: f64) -> Client {
        Client {
            id: Some(id),
            x: Some(x),
            y: Some(y),
            width: Some(width),
            height: Some(height),
            ..Default::default()
        }
    }

    fn position(x: Option<f64>, y: Option<f64>) -> Position {
        Position { x, y }
    }

    fn monitor(name: &str, tags: &[i64]) -> Monitor {
        Monitor {
            name: Some(name.to_owned()),
            active_tags: tags.to_vec(),
        }
    }

    #[test]
    fn parses_compositor_client_payload() {
        let payload: ClientsPayload = serde_json::from_str(
            r#"{"clients":[
                {"id":12,"foreign_toplevel_id":"abc","title":"Demo","monitor":"DP-1",
                 "tags":[3],"is_visible":true,"is_focused":false,"is_floating":false,
                 "is_minimized":false,"width":320,"height":200,"x":10,"y":20}
            ]}"#,
        )
        .unwrap();
        assert_eq!(payload.clients.len(), 1);
        let client = &payload.clients[0];
        assert_eq!(client.id, Some(12));
        assert_eq!(client.foreign_toplevel_id.as_deref(), Some("abc"));
        assert_eq!(client.is_visible, Some(true));
        let cursor = position(Some(50.), Some(60.));
        let monitors = [monitor("DP-1", &[3])];
        assert_eq!(
            choose_client(Some(&cursor), &payload.clients, &monitors, None).map(|c| c.id),
            Some(Some(12))
        );
    }

    #[test]
    fn visibility_uses_flag_then_active_tags() {
        let mut active = client(1, 0., 0., 100., 100.);
        active.tags = Some(vec![2]);
        let visible = client(2, 0., 0., 100., 100.);
        let mut hidden_flag = client(3, 0., 0., 100., 100.);
        hidden_flag.is_visible = Some(false);
        let mut minimized = client(4, 0., 0., 100., 100.);
        minimized.is_visible = Some(true);
        minimized.is_minimized = true;
        let mut swallowed = client(5, 0., 0., 100., 100.);
        swallowed.is_visible = Some(true);
        swallowed.is_swallowedby = true;
        let empty = client(6, 0., 0., 0., 100.);
        let monitors = [monitor("DP-1", &[1])];
        let map = active_tags(&monitors);
        assert!(!is_client_visible(&active, &map));
        assert!(is_client_visible(&visible, &map));
        assert!(!is_client_visible(&hidden_flag, &map));
        assert!(!is_client_visible(&minimized, &map));
        assert!(!is_client_visible(&swallowed, &map));
        assert!(!is_client_visible(&empty, &map));

        let mut tagged = client(7, 0., 0., 100., 100.);
        tagged.monitor = Some("DP-1".into());
        tagged.tags = Some(vec![1]);
        assert!(is_client_visible(&tagged, &map));
        tagged.monitor = Some("HDMI-A-1".into());
        assert!(!is_client_visible(&tagged, &map));
        tagged.monitor = None;
        tagged.tags = None;
        tagged.tag = Some(1);
        assert!(!is_client_visible(&tagged, &map));
    }

    #[test]
    fn cursor_selection_uses_padding_and_ignores_hidden_windows() {
        let cursor = position(Some(103.), Some(50.));
        let monitors = [monitor("DP-1", &[1])];
        let mut hidden = client(1, 0., 0., 100., 100.);
        hidden.is_visible = Some(false);
        let visible = client(2, 0., 0., 100., 100.);
        let mut focused = client(3, 500., 500., 100., 100.);
        focused.is_focused = true;
        let clients = [hidden, visible, focused.clone()];
        assert_eq!(
            choose_client(Some(&cursor), &clients, &monitors, Some(&focused)).map(|c| c.id),
            Some(Some(2))
        );
        let outside = position(Some(112.), Some(50.));
        assert_eq!(
            choose_client(Some(&outside), &clients, &monitors, Some(&focused)).map(|c| c.id),
            None
        );
    }

    #[test]
    fn overlapping_windows_follow_the_expected_ranking() {
        let cursor = position(Some(50.), Some(50.));
        let monitors = [monitor("DP-1", &[1])];
        let mut focused = client(1, 0., 0., 100., 100.);
        focused.is_focused = true;
        let mut floating = client(2, 0., 0., 60., 60.);
        floating.is_floating = true;
        let regular_large = client(3, 0., 0., 300., 300.);
        let mut fullscreen = client(4, 0., 0., 200., 200.);
        fullscreen.is_fullscreen = true;
        let mut scratchpad = client(5, 0., 0., 60., 60.);
        scratchpad.is_scratchpad = true;

        let clients = [focused.clone(), floating.clone(), regular_large];
        assert_eq!(
            choose_client(Some(&cursor), &clients, &monitors, Some(&focused)).map(|c| c.id),
            Some(Some(2))
        );
        let clients = [focused.clone(), floating];
        assert_eq!(
            choose_client(Some(&cursor), &clients, &monitors, Some(&focused)).map(|c| c.id),
            Some(Some(2))
        );
        let clients = [focused.clone(), scratchpad];
        assert_eq!(
            choose_client(Some(&cursor), &clients, &monitors, Some(&focused)).map(|c| c.id),
            Some(Some(5))
        );
        let clients = [focused.clone(), fullscreen];
        assert_eq!(
            choose_client(Some(&cursor), &clients, &monitors, Some(&focused)).map(|c| c.id),
            Some(Some(4))
        );
        let clients = [focused.clone(), client(6, 0., 0., 100., 100.)];
        assert_eq!(
            choose_client(Some(&cursor), &clients, &monitors, Some(&focused)).map(|c| c.id),
            Some(Some(1))
        );
    }

    #[test]
    fn missing_cursor_falls_back_to_visible_focused_window() {
        let monitors = [monitor("DP-1", &[1])];
        let mut focused = client(1, 500., 500., 100., 100.);
        focused.is_focused = true;
        let empty = position(None, None);
        assert_eq!(
            choose_client(Some(&empty), &[], &monitors, Some(&focused)).map(|c| c.id),
            Some(Some(1))
        );
        assert_eq!(
            choose_client(None, &[], &monitors, Some(&focused)).map(|c| c.id),
            Some(Some(1))
        );
        focused.is_minimized = true;
        assert!(choose_client(None, &[], &monitors, Some(&focused)).is_none());
        assert!(choose_client(None, &[], &monitors, None).is_none());
    }

    #[test]
    fn builds_grim_geometry_from_window_bounds() {
        assert_eq!(
            geometry(&client(1, 10.4, 20.6, 300.2, 199.8)).as_deref(),
            Some("10,21 300x200")
        );
        assert_eq!(
            geometry(&client(1, -10., 20., 300., 200.)).as_deref(),
            Some("-10,20 300x200")
        );
        assert_eq!(geometry(&client(1, 0., 0., 0., 200.)), None);
        assert_eq!(geometry(&client(1, 0., 0., f64::NAN, 200.)), None);
    }
}
