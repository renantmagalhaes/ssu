use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn stdin_to_png_in_configured_directory() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::create_dir(root.join("ssu")).unwrap();
    fs::write(root.join("ssu/settings.toml"), "directory = 'captures'").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_ssu"))
        .current_dir(root)
        .env("XDG_CONFIG_HOME", root)
        .env("SSU_CONFIG_DIR", root.join("ssu"))
        .args(["--stdin", "--save"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pixels = image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255]));
    pixels[(0, 0)] = image::Rgba([90, 80, 70, 0]);
    let mut data = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut data, image::ImageFormat::Png).unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(data.get_ref())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let filename = String::from_utf8(output.stdout).unwrap();
    let path = root.join(filename.trim());
    assert_eq!(path.parent(), Some(root.join("captures").as_path()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    }
    pixels[(0, 0)] = image::Rgba([0; 4]);
    assert_eq!(image::open(path).unwrap().to_rgba8(), pixels);
}
