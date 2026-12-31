use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use crate::arena::{Node, PathArena, VolumeInfo};

const MAGIC: &[u8; 4] = b"SPTX";
const VERSION: u32 = 1;

pub fn default_cache_path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("spotthings").join("index.bin"))
}

pub fn save_arena(arena: &PathArena, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp_path = path.with_extension("bin.tmp");
    let file = File::create(&tmp_path)?;
    let mut w = BufWriter::with_capacity(64 * 1024, file);

    w.write_all(MAGIC)?;
    w.write_all(&VERSION.to_le_bytes())?;

    let volumes = arena.volumes();
    let vol_count = u32::try_from(volumes.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "too many volumes"))?;
    w.write_all(&vol_count.to_le_bytes())?;
    for vol in volumes {
        w.write_all(&[vol.id])?;
        write_str(&mut w, &vol.root_path.to_string_lossy())?;
        write_str(&mut w, &vol.label)?;
        write_str(&mut w, &vol.fs_type)?;
    }

    let nodes = arena.nodes();
    let node_count = u32::try_from(nodes.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "too many nodes"))?;
    w.write_all(&node_count.to_le_bytes())?;
    for node in nodes {
        w.write_all(&node.parent.to_le_bytes())?;
        w.write_all(&node.name_offset.to_le_bytes())?;
        w.write_all(&node.name_len.to_le_bytes())?;
        w.write_all(&[node.flags, node.volume_id])?;
    }

    let names = arena.names_bytes();
    let names_len = u64::try_from(names.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "names buffer too large"))?;
    w.write_all(&names_len.to_le_bytes())?;
    w.write_all(names)?;

    w.flush()?;
    drop(w);

    fs::rename(&tmp_path, path)?;
    Ok(())
}

pub fn load_arena(path: &Path) -> io::Result<PathArena> {
    let file = File::open(path)?;
    let mut r = BufReader::with_capacity(64 * 1024, file);

    let mut magic = [0u8; 4];
    r.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid cache magic",
        ));
    }

    let version = read_u32(&mut r)?;
    if version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported cache version",
        ));
    }

    let vol_count = read_u32(&mut r)? as usize;
    let mut volumes = Vec::with_capacity(vol_count);
    for _ in 0..vol_count {
        let mut id_buf = [0u8; 1];
        r.read_exact(&mut id_buf)?;
        let root_path = PathBuf::from(read_str(&mut r)?);
        let label = read_str(&mut r)?;
        let fs_type = read_str(&mut r)?;
        volumes.push(VolumeInfo {
            id: id_buf[0],
            root_path,
            label,
            fs_type,
        });
    }

    let node_count = read_u32(&mut r)? as usize;
    let mut nodes = Vec::with_capacity(node_count);
    let mut node_buf = [0u8; 12];
    for _ in 0..node_count {
        r.read_exact(&mut node_buf)?;
        nodes.push(Node {
            parent: u32::from_le_bytes([node_buf[0], node_buf[1], node_buf[2], node_buf[3]]),
            name_offset: u32::from_le_bytes([node_buf[4], node_buf[5], node_buf[6], node_buf[7]]),
            name_len: u16::from_le_bytes([node_buf[8], node_buf[9]]),
            flags: node_buf[10],
            volume_id: node_buf[11],
        });
    }

    let names_len = read_u64(&mut r)? as usize;
    let mut names_bytes = vec![0u8; names_len];
    r.read_exact(&mut names_bytes)?;
    let names = String::from_utf8(names_bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf-8 in names"))?;

    Ok(PathArena::from_parts(volumes, nodes, names))
}

fn write_str(w: &mut impl Write, s: &str) -> io::Result<()> {
    let len = u32::try_from(s.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "string too long"))?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(s.as_bytes())
}

fn read_str(r: &mut impl Read) -> io::Result<String> {
    let len = read_u32(r)? as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    String::from_utf8(buf)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf-8 string"))
}

fn read_u32(r: &mut impl Read) -> io::Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_u64(r: &mut impl Read) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::NO_PARENT;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn round_trips_arena_snapshot() {
        let mut arena = PathArena::new();
        let vol = arena
            .add_volume(PathBuf::from("/home/user"), "Home".into(), "home".into())
            .unwrap();
        let docs = arena.push_node(NO_PARENT, "Documents", true, vol).unwrap();
        let file = arena.push_node(docs, "notes.md", false, vol).unwrap();

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("spotthings_cache_test_{unique}.bin"));

        save_arena(&arena, &path).unwrap();
        let loaded = load_arena(&path).unwrap();
        let _ = fs::remove_file(&path);

        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded.volumes().len(), 1);
        assert_eq!(
            loaded.full_path(file),
            PathBuf::from("/home/user/Documents/notes.md")
        );
        assert!(loaded.is_dir(docs));
        assert!(!loaded.is_dir(file));
    }
}
