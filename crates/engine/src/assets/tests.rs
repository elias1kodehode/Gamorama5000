use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Fixture(pub PathBuf);

impl Fixture {
    pub(super) fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "gamorama5000-asset-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn logical_paths_are_portable_and_bounded() {
    for valid in [
        "sprites/player.png",
        "audio/effects/pop.wav",
        "a_b-c.0.png",
        "com0.png",
    ] {
        assert_eq!(AssetPath::new(valid).unwrap().as_str(), valid);
    }
    for invalid in [
        "",
        "/a",
        "a/",
        "a//b",
        ".",
        "..",
        "a/../b",
        "a/./b",
        "C:/a",
        "c:/a",
        "//host/share",
        "a\\b",
        "A.png",
        "é.png",
        "a\0b",
        "a b",
        "a?b",
        "a.",
        "aux",
        "nul.png",
        "prn.ext.tga",
        "con",
        "com1.foo",
        "lpt9/foo",
        "com¹.x",
    ] {
        assert!(
            matches!(
                AssetPath::new(invalid).unwrap_err().kind,
                AssetErrorKind::InvalidPath
            ),
            "{invalid:?}"
        );
    }
    let max = ["a".repeat(255), "b".repeat(256)].join("/");
    assert!(AssetPath::new(&max).is_ok());
    assert!(AssetPath::new(&(max + "c")).is_err());
}

#[test]
fn invalid_root_missing_and_non_regular_file_are_distinct() {
    let fixture = Fixture::new();
    let file = fixture.0.join("file");
    fs::write(&file, b"test").unwrap();
    for invalid in [&fixture.0.join("missing"), &file] {
        assert!(matches!(
            AssetRoot::open(invalid).unwrap_err().kind,
            AssetErrorKind::InvalidRoot(_)
        ));
    }
    let root = AssetRoot::open(&fixture.0).unwrap();
    let missing = AssetPath::new("missing").unwrap();
    let error = root.read(missing, 8).unwrap_err();
    assert!(matches!(error.kind, AssetErrorKind::MissingFile));
    assert_eq!(error.logical_path.as_deref(), Some("missing"));
    fs::create_dir(fixture.0.join("folder")).unwrap();
    assert!(matches!(
        root.read(AssetPath::new("folder").unwrap(), 8)
            .unwrap_err()
            .kind,
        AssetErrorKind::NotRegularFile
    ));
}

#[test]
fn metadata_and_actual_read_are_both_bounded() {
    let fixture = Fixture::new();
    let key = AssetPath::new("sample").unwrap();
    let path = fixture.0.join(key.as_str());
    fs::write(&path, b"12345").unwrap();
    let root = AssetRoot::open(&fixture.0).unwrap();
    assert_eq!(root.read(key, 5).unwrap(), b"12345");
    assert!(matches!(
        root.read(key, 4).unwrap_err().kind,
        AssetErrorKind::Limit(_)
    ));
    assert_eq!(
        read_bounded(b"12345".as_slice(), key, 1, 5).unwrap(),
        b"12345"
    );
    assert!(matches!(
        read_bounded(b"12345".as_slice(), key, 1, 4)
            .unwrap_err()
            .kind,
        AssetErrorKind::Limit(_)
    ));
    assert!(read_bounded(b"".as_slice(), key, 0, 0).unwrap().is_empty());
}

#[test]
fn relative_root_stays_bound_after_working_directory_changes() {
    const CHILD: &str = "GAMORAMA_ASSET_CWD_TEST";
    if std::env::var_os(CHILD).is_some() {
        let root = AssetRoot::open("content").unwrap();
        assert!(root.directory().is_absolute());
        std::env::set_current_dir("..").unwrap();
        assert_eq!(
            root.read(AssetPath::new("nested/file").unwrap(), 5)
                .unwrap(),
            b"asset"
        );
        return;
    }
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.0.join("content/nested")).unwrap();
    fs::write(fixture.0.join("content/nested/file"), b"asset").unwrap();
    let name = format!(
        "{}::relative_root_stays_bound_after_working_directory_changes",
        module_path!().split_once("::").unwrap().1
    );
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name])
        .current_dir(&fixture.0)
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{output:?}"
    );
}

#[cfg(any(unix, windows))]
#[test]
fn directory_links_cannot_escape_root() {
    let fixture = Fixture::new();
    let content = fixture.0.join("content");
    let outside = fixture.0.join("content-outside");
    fs::create_dir(&content).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("file"), b"outside").unwrap();
    let link = content.join("link");
    directory_link(&outside, &link);
    let root = AssetRoot::open(content).unwrap();
    let result = root.read(AssetPath::new("link/file").unwrap(), 8);
    assert!(matches!(
        result.unwrap_err().kind,
        AssetErrorKind::OutsideRoot
    ));
}

#[cfg(unix)]
pub(super) fn directory_link(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
pub(super) fn directory_link(target: &Path, link: &Path) {
    match std::os::windows::fs::symlink_dir(target, link) {
        Ok(()) => {}
        Err(error) if error.raw_os_error() == Some(1314) => {
            // Junctions work on the development filesystem without symlink privilege.
            let output = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command",
                       "New-Item -ItemType Junction -Path $env:GAMORAMA_TEST_LINK -Target $env:GAMORAMA_TEST_TARGET -ErrorAction Stop | Out-Null"])
                .env("GAMORAMA_TEST_LINK", link)
                .env("GAMORAMA_TEST_TARGET", target)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            eprintln!("Used a directory junction fallback");
        }
        Err(error) => panic!("could not create fixture link: {error}"),
    }
}
