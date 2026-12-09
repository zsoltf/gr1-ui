//! Install a GR-1 firmware update archive from Phoenix, as the official
//! 3.4.4 updater does (`install_firmware` in its GUI): unpack it beside the
//! application, swap it in keeping the previous one as `GR-1.old`, then merge
//! the archive's root, etc, boot and usr trees into the system. Any
//! `gr1_firmware_*.tgz` installs this way: a Phoenix build or official
//! firmware, newer or older, as long as it is 3.4.4 or later.
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
};

/// The oldest firmware the official 3.4.4 updater accepts on this unit.
pub const MINIMUM: (u32, u32, u32) = (3, 4, 4);

/// Where the application and the system trees live; tests use a scratch root.
pub struct Paths {
    pub home: PathBuf,
    pub system: PathBuf,
}
impl Paths {
    pub fn device() -> Self {
        Self {
            home: "/home/sysop".into(),
            system: "/".into(),
        }
    }
}

/// The firmware version in an update's file name, as the official updater
/// reads it: the first `d.d.d` followed somewhere by `_`.
pub fn version(name: &str) -> Option<(u32, u32, u32)> {
    let b = name.as_bytes();
    (0..b.len().saturating_sub(4)).find_map(|i| {
        let w = &b[i..i + 5];
        let digits = [w[0], w[2], w[4]];
        (digits.iter().all(u8::is_ascii_digit)
            && w[1] == b'.'
            && w[3] == b'.'
            && b[i + 5..].contains(&b'_'))
        .then(|| {
            let [a, b, c] = digits.map(|d| (d - b'0') as u32);
            (a, b, c)
        })
    })
}

/// The Phoenix build an update file carries (`..._ui_<rev>.tgz`), if any.
pub fn phoenix_revision(name: &str) -> Option<&str> {
    let rev = name.strip_suffix(".tgz")?.rsplit_once("_ui_")?.1;
    (rev.len() >= 7 && rev.chars().all(|c| c.is_ascii_hexdigit())).then_some(rev)
}

pub fn install(file: &Path, paths: &Paths) -> Result<(), String> {
    let name = file
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Unreadable update file name")?;
    match version(name) {
        Some(v) if v >= MINIMUM => {}
        _ => return Err("Firmware version doesn't meet minimum 3.4.4".into()),
    }
    let installed = paths.home.join("GR-1");
    let new = paths.home.join("GR-1.new");
    let old = paths.home.join("GR-1.old");
    if new.exists() {
        fs::remove_dir_all(&new).map_err(|e| format!("Cannot clear GR-1.new: {e}"))?;
    }
    fs::create_dir_all(&new).map_err(|e| format!("Cannot create GR-1.new: {e}"))?;
    let unpacked = (|| {
        check_members(file)?;
        run(
            "tar",
            &[
                "-xzf".as_ref(),
                file.as_os_str(),
                "-C".as_ref(),
                new.as_os_str(),
            ],
        )?;
        if !new.join("grui").is_dir() {
            return Err("Not a GR-1 firmware archive".to_string());
        }
        verify_phoenix(&new.join("grui/gr1-ui"))
    })();
    if let Err(e) = unpacked {
        let _ = fs::remove_dir_all(&new);
        return Err(e);
    }
    // From here the official updater's order: settings it keeps, the swap,
    // then the system trees.
    let config = paths.system.join("boot/config.txt");
    let text = fs::read_to_string(&config).unwrap_or_default();
    let keep_config = text.lines().any(|l| {
        let l = l.replace([' ', '\t'], "");
        l.starts_with("dtparam=sd_overclock") || l.starts_with("display_rotate=0x")
    });
    if old.exists() {
        fs::remove_dir_all(&old).map_err(|e| format!("Cannot remove GR-1.old: {e}"))?;
    }
    if installed.exists() {
        fs::rename(&installed, &old).map_err(|e| format!("Cannot keep GR-1.old: {e}"))?;
    }
    fs::rename(&new, &installed).map_err(|e| format!("Cannot install GR-1: {e}"))?;
    merge(&installed.join("root"), &paths.system.join("root"))?;
    merge(&installed.join("etc"), &paths.system.join("etc"))?;
    let original = paths.system.join("boot/config.txt.org");
    if config.exists() {
        fs::copy(&config, &original).map_err(|e| format!("Cannot keep config.txt: {e}"))?;
    }
    merge(&installed.join("boot"), &paths.system.join("boot"))?;
    merge(&installed.join("usr"), &paths.system.join("usr"))?;
    if keep_config && original.exists() {
        fs::copy(&original, &config).map_err(|e| format!("Cannot restore config.txt: {e}"))?;
    }
    run("sync", &[])
}

/// Refuse absolute or parent-relative members before anything is unpacked.
fn check_members(file: &Path) -> Result<(), String> {
    let out = Command::new("tar")
        .args(["-tzf".as_ref(), file.as_os_str()])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("The update file is damaged".into());
    }
    let list = String::from_utf8_lossy(&out.stdout);
    if list.trim().is_empty() {
        return Err("The update file is empty".into());
    }
    for member in list.lines() {
        if member.starts_with('/') || member.split('/').any(|p| p == "..") {
            return Err(format!("Unsafe path in the update: {member}"));
        }
    }
    Ok(())
}

/// A Phoenix build's runtime must match its own checksums.
fn verify_phoenix(dir: &Path) -> Result<(), String> {
    let Ok(sums) = fs::read_to_string(dir.join("SHA256SUMS")) else {
        return Ok(());
    };
    for line in sums.lines().filter(|l| !l.trim().is_empty()) {
        let (hash, name) = line.split_once("  ").ok_or("Damaged Phoenix checksums")?;
        // Hash as a stream: a file in the archive may be larger than memory.
        let mut file =
            fs::File::open(dir.join(name)).map_err(|_| format!("Missing Phoenix file {name}"))?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut file, &mut hasher).map_err(|e| format!("Phoenix file {name}: {e}"))?;
        if format!("{:x}", hasher.finalize()) != hash {
            return Err(format!("Phoenix file {name} does not match its checksum"));
        }
    }
    Ok(())
}

/// The official updater's `copytree`: merge into the destination, replacing
/// files and skipping names that start with a dot.
fn merge(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(dst).map_err(|e| format!("Cannot create {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let (s, d) = (entry.path(), dst.join(entry.file_name()));
        if s.is_dir() {
            merge(&s, &d)?;
        } else if let Err(e) = fs::copy(&s, &d) {
            // A running program cannot be rewritten in place; replace it.
            if e.raw_os_error() != Some(libc::ETXTBSY) && e.kind() != ErrorKind::PermissionDenied {
                return Err(format!("Cannot copy {}: {e}", d.display()));
            }
            let next = d.with_extension("gr1-next");
            fs::copy(&s, &next)
                .and_then(|_| fs::rename(&next, &d))
                .map_err(|e| format!("Cannot copy {}: {e}", d.display()))?;
        }
    }
    Ok(())
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("{program} failed"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(dir: &Path, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let tree = dir.join(format!("{name}.tree"));
        for (path, data) in files {
            let p = tree.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
        }
        let file = dir.join(name);
        let status = Command::new("tar")
            .args([
                "-czf".as_ref(),
                file.as_os_str(),
                "-C".as_ref(),
                tree.as_os_str(),
                ".".as_ref(),
            ])
            .env("COPYFILE_DISABLE", "1")
            .status()
            .unwrap();
        assert!(status.success());
        file
    }

    fn scratch() -> (tempfile_dir::Dir, Paths) {
        let dir = tempfile_dir::Dir::new();
        let paths = Paths {
            home: dir.0.join("home"),
            system: dir.0.join("system"),
        };
        fs::create_dir_all(paths.home.join("GR-1/grui")).unwrap();
        fs::write(paths.home.join("GR-1/grui/run.sh"), b"current").unwrap();
        fs::create_dir_all(paths.system.join("boot")).unwrap();
        fs::create_dir_all(paths.system.join("etc")).unwrap();
        fs::write(
            paths.system.join("boot/config.txt"),
            b"display_rotate=0x10000\n",
        )
        .unwrap();
        fs::write(paths.system.join("etc/keep"), b"untouched").unwrap();
        (dir, paths)
    }

    mod tempfile_dir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let p = std::env::temp_dir().join(format!(
                    "gr1-firmware-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&p).unwrap();
                Self(p)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn reads_versions_and_builds_like_the_official_updater() {
        assert_eq!(version("gr1_firmware_3.4.4_24117ba.tgz"), Some((3, 4, 4)));
        assert_eq!(
            version("gr1_firmware_3.4.4_ui_0168ccf.tgz"),
            Some((3, 4, 4))
        );
        assert_eq!(version("gr1_firmware_3.4.tgz"), None);
        assert_eq!(
            phoenix_revision("gr1_firmware_3.4.4_ui_0168ccf.tgz"),
            Some("0168ccf")
        );
        assert_eq!(phoenix_revision("gr1_firmware_3.4.4_24117ba.tgz"), None);
    }

    #[test]
    fn installs_swaps_and_merges_the_system_trees() {
        let (dir, paths) = scratch();
        let sum = format!("{:x}  gr1-ui\n", Sha256::digest(b"phoenix"));
        let file = archive(
            &dir.0,
            "gr1_firmware_3.4.4_ui_abcdef1.tgz",
            &[
                ("grui/run.sh", b"new launcher"),
                ("grui/gr1-ui/gr1-ui", b"phoenix"),
                ("grui/gr1-ui/SHA256SUMS", sum.as_bytes()),
                ("etc/systemd/rungr.service", b"service"),
                ("boot/config.txt", b"official config\n"),
                ("root/rungr.new", b"startup"),
            ],
        );
        install(&file, &paths).unwrap();
        let read = |p: PathBuf| fs::read_to_string(p).unwrap();
        assert_eq!(read(paths.home.join("GR-1/grui/run.sh")), "new launcher");
        assert_eq!(
            read(paths.home.join("GR-1.old/grui/run.sh")),
            "current",
            "previous kept"
        );
        assert!(!paths.home.join("GR-1.new").exists());
        assert_eq!(
            read(paths.system.join("etc/systemd/rungr.service")),
            "service"
        );
        assert_eq!(
            read(paths.system.join("etc/keep")),
            "untouched",
            "merged, not replaced"
        );
        assert_eq!(read(paths.system.join("root/rungr.new")), "startup");
        // A rotated display keeps its own config.txt, as the official updater does.
        assert_eq!(
            read(paths.system.join("boot/config.txt")),
            "display_rotate=0x10000\n"
        );
        assert_eq!(
            read(paths.system.join("boot/config.txt.org")),
            "display_rotate=0x10000\n"
        );
        // Installing again (a rollback) replaces GR-1.old with this build.
        let back = archive(
            &dir.0,
            "gr1_firmware_3.4.4_24117ba.tgz",
            &[("grui/run.sh", b"stock")],
        );
        install(&back, &paths).unwrap();
        assert_eq!(read(paths.home.join("GR-1/grui/run.sh")), "stock");
        assert_eq!(
            read(paths.home.join("GR-1.old/grui/run.sh")),
            "new launcher"
        );
    }

    #[test]
    fn refuses_damaged_old_or_foreign_archives_without_changes() {
        let (dir, paths) = scratch();
        let before = || fs::read_to_string(paths.home.join("GR-1/grui/run.sh")).unwrap();
        let old = archive(&dir.0, "gr1_firmware_3.4.3_x.tgz", &[("grui/run.sh", b"x")]);
        assert!(install(&old, &paths).unwrap_err().contains("minimum"));
        let foreign = archive(&dir.0, "gr1_firmware_3.4.4_y.tgz", &[("music/a.wav", b"x")]);
        assert!(install(&foreign, &paths)
            .unwrap_err()
            .contains("Not a GR-1"));
        let bad = archive(
            &dir.0,
            "gr1_firmware_3.4.4_ui_abcdef2.tgz",
            &[
                ("grui/gr1-ui/gr1-ui", b"tampered"),
                (
                    "grui/gr1-ui/SHA256SUMS",
                    format!("{}  gr1-ui\n", "0".repeat(64)).as_bytes(),
                ),
            ],
        );
        assert!(install(&bad, &paths).unwrap_err().contains("checksum"));
        let broken = dir.0.join("gr1_firmware_3.4.4_z.tgz");
        fs::write(&broken, b"not gzip").unwrap();
        assert!(install(&broken, &paths).is_err());
        assert_eq!(before(), "current");
        assert!(!paths.home.join("GR-1.old").exists());
        assert!(!paths.home.join("GR-1.new").exists());
    }
}
