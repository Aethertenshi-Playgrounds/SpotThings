use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexRoot {
    pub path: PathBuf,
    pub label: String,
    pub fs_type: String,
}

/// Unescape octal escape sequences used in `/proc/mounts` (e.g. `\040` -> `' '`).
pub fn unescape_mount_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let d1 = bytes[i + 1];
            let d2 = bytes[i + 2];
            let d3 = bytes[i + 3];
            if (b'0'..=b'7').contains(&d1)
                && (b'0'..=b'7').contains(&d2)
                && (b'0'..=b'7').contains(&d3)
            {
                let value = ((d1 - b'0') << 6) | ((d2 - b'0') << 3) | (d3 - b'0');
                out.push(value);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }

    String::from_utf8_lossy(&out).into_owned()
}

/// Parse `/proc/mounts` content and return mounted NTFS drives under standard mount prefixes.
pub fn parse_proc_mounts(content: &str) -> Vec<IndexRoot> {
    let mut roots = Vec::new();

    for line in content.lines() {
        let mut parts = line.split_whitespace();
        let Some(_device) = parts.next() else {
            continue;
        };
        let Some(raw_mount) = parts.next() else {
            continue;
        };
        let Some(fs_type) = parts.next() else {
            continue;
        };

        if !matches!(fs_type, "ntfs3" | "ntfs" | "fuseblk") {
            continue;
        }

        let mount_str = unescape_mount_path(raw_mount);
        if !(mount_str.starts_with("/media/")
            || mount_str.starts_with("/mnt/")
            || mount_str.starts_with("/run/media/"))
        {
            continue;
        }

        let path = PathBuf::from(&mount_str);
        let label = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| mount_str.clone());

        roots.push(IndexRoot {
            path,
            label,
            fs_type: fs_type.to_owned(),
        });
    }

    roots
}

/// Discover `$HOME` and (on Linux) any mounted NTFS drives from `/proc/mounts`.
pub fn discover_roots() -> Vec<IndexRoot> {
    let mut roots = Vec::new();

    if let Some(home) = dirs::home_dir() {
        roots.push(IndexRoot {
            path: home,
            label: "Home".to_owned(),
            fs_type: "home".to_owned(),
        });
    }

    #[cfg(target_os = "linux")]
    if let Ok(mounts) = std::fs::read_to_string("/proc/mounts") {
        roots.extend(parse_proc_mounts(&mounts));
    }

    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_octal_sequences() {
        assert_eq!(
            unescape_mount_path(r"/media/user/My\040Drive\011A\134B"),
            "/media/user/My Drive\tA\\B"
        );
    }

    #[test]
    fn parses_linux_mint_proc_mounts() {
        let sample = "\
/dev/nvme0n1p2 / ext4 rw,relatime,errors=remount-ro 0 0
tmpfs /run tmpfs rw,nosuid,nodev,noexec 0 0
/dev/sda1 /media/hasan/Data\\040Drive fuseblk rw,nosuid,nodev,relatime 0 0
/dev/sdb2 /mnt/Games ntfs3 rw,relatime 0 0
/dev/sdc1 /boot/efi vfat rw,relatime 0 0
/dev/sdd1 /run/media/hasan/Backup ntfs rw,relatime 0 0
/dev/sde1 /other/place ntfs3 rw,relatime 0 0
";
        let roots = parse_proc_mounts(sample);
        assert_eq!(roots.len(), 3);
        assert_eq!(roots[0].path, PathBuf::from("/media/hasan/Data Drive"));
        assert_eq!(roots[0].label, "Data Drive");
        assert_eq!(roots[0].fs_type, "fuseblk");

        assert_eq!(roots[1].path, PathBuf::from("/mnt/Games"));
        assert_eq!(roots[1].fs_type, "ntfs3");

        assert_eq!(roots[2].path, PathBuf::from("/run/media/hasan/Backup"));
        assert_eq!(roots[2].fs_type, "ntfs");
    }
}
