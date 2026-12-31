use std::path::PathBuf;

pub const NO_PARENT: u32 = u32::MAX;
pub const FLAG_IS_DIR: u8 = 1 << 0;

/// Compact 12-byte representation of a single filesystem entry.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Node {
    pub parent: u32,
    pub name_offset: u32,
    pub name_len: u16,
    pub flags: u8,
    pub volume_id: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeInfo {
    pub id: u8,
    pub root_path: PathBuf,
    pub label: String,
    pub fs_type: String,
}

/// Parent-index path arena storing filenames contiguously in a single `String`.
#[derive(Debug, Default, Clone)]
pub struct PathArena {
    volumes: Vec<VolumeInfo>,
    nodes: Vec<Node>,
    names: String,
}

impl PathArena {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_volume(&mut self, root_path: PathBuf, label: String, fs_type: String) -> Option<u8> {
        let id = u8::try_from(self.volumes.len()).ok()?;
        self.volumes.push(VolumeInfo {
            id,
            root_path,
            label,
            fs_type,
        });
        Some(id)
    }

    pub fn volumes(&self) -> &[VolumeInfo] {
        &self.volumes
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn names_bytes(&self) -> &[u8] {
        self.names.as_bytes()
    }

    pub fn from_parts(volumes: Vec<VolumeInfo>, nodes: Vec<Node>, names: String) -> Self {
        Self {
            volumes,
            nodes,
            names,
        }
    }

    pub fn push_node(&mut self, parent: u32, name: &str, is_dir: bool, volume_id: u8) -> Option<u32> {
        let node_id = u32::try_from(self.nodes.len()).ok()?;
        let name_offset = u32::try_from(self.names.len()).ok()?;

        // Safely clamp extremely long filenames on a UTF-8 char boundary.
        let stored_name = if name.len() > u16::MAX as usize {
            let mut end = u16::MAX as usize;
            while end > 0 && !name.is_char_boundary(end) {
                end -= 1;
            }
            &name[..end]
        } else {
            name
        };

        let name_len = stored_name.len() as u16;
        if self.names.len().checked_add(stored_name.len())? > u32::MAX as usize {
            return None;
        }

        self.names.push_str(stored_name);
        let flags = if is_dir { FLAG_IS_DIR } else { 0 };
        self.nodes.push(Node {
            parent,
            name_offset,
            name_len,
            flags,
            volume_id,
        });
        Some(node_id)
    }

    #[inline]
    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.get(id as usize)
    }

    #[inline]
    pub fn name(&self, id: u32) -> &str {
        let node = &self.nodes[id as usize];
        let start = node.name_offset as usize;
        let end = start + node.name_len as usize;
        &self.names[start..end]
    }

    #[inline]
    pub fn is_dir(&self, id: u32) -> bool {
        (self.nodes[id as usize].flags & FLAG_IS_DIR) != 0
    }

    pub fn full_path(&self, id: u32) -> PathBuf {
        let Some(first) = self.nodes.get(id as usize) else {
            return PathBuf::new();
        };
        let vol_idx = first.volume_id as usize;
        let Some(volume) = self.volumes.get(vol_idx) else {
            return PathBuf::new();
        };

        let mut segments = Vec::new();
        let mut current = id;
        while current != NO_PARENT {
            let node = &self.nodes[current as usize];
            let start = node.name_offset as usize;
            let end = start + node.name_len as usize;
            segments.push(&self.names[start..end]);
            current = node.parent;
        }

        let mut path = volume.root_path.clone();
        for segment in segments.into_iter().rev() {
            path.push(segment);
        }
        path
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Approximate heap memory used by the arena buffers.
    pub fn estimated_bytes(&self) -> usize {
        let nodes_bytes = self.nodes.capacity() * std::mem::size_of::<Node>();
        let names_bytes = self.names.capacity();
        let volumes_bytes = self.volumes.capacity() * std::mem::size_of::<VolumeInfo>()
            + self
                .volumes
                .iter()
                .map(|v| v.root_path.as_os_str().len() + v.label.len() + v.fs_type.len())
                .sum::<usize>();
        nodes_bytes + names_bytes + volumes_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_is_12_bytes() {
        assert_eq!(std::mem::size_of::<Node>(), 12);
    }

    #[test]
    fn full_path_reconstruction() {
        let mut arena = PathArena::new();
        let vol = arena
            .add_volume(PathBuf::from("/home/user"), "Home".into(), "home".into())
            .unwrap();
        let docs = arena.push_node(NO_PARENT, "Documents", true, vol).unwrap();
        let proj = arena.push_node(docs, "SpotThings", true, vol).unwrap();
        let file = arena.push_node(proj, "main.rs", false, vol).unwrap();

        assert_eq!(arena.name(file), "main.rs");
        assert!(arena.is_dir(proj));
        assert!(!arena.is_dir(file));
        assert_eq!(
            arena.full_path(file),
            PathBuf::from("/home/user/Documents/SpotThings/main.rs")
        );
        assert_eq!(arena.len(), 3);
        assert!(arena.estimated_bytes() >= 3 * 12);
    }

    #[test]
    fn clamp_long_utf8_name_safely() {
        let mut arena = PathArena::new();
        let vol = arena
            .add_volume(PathBuf::from("/"), "Root".into(), "test".into())
            .unwrap();
        let long_name = "é".repeat(40_000); // 80,000 bytes (> u16::MAX)
        let id = arena.push_node(NO_PARENT, &long_name, false, vol).unwrap();
        assert!(arena.name(id).len() <= u16::MAX as usize);
        assert!(arena.name(id).is_char_boundary(arena.name(id).len()));
    }
}
