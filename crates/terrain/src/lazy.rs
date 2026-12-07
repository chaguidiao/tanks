//! A u8 raster kept zstd-compressed until first use (TODO H6: a 16 km map has one planning
//! raster per vehicle class, 16 MB each, and a scenario uses a handful of them).
//!
//! A loaded baked map verifies every layer when it loads (decode, hash, drop) and keeps only the
//! compressed bytes; the first read decodes the layer once. A freshly baked layer is held
//! decoded. Reads go through `Deref<Target = Grid<u8>>`, so `&layer.speed` coerces to
//! `&Grid<u8>`.

use std::ops::Deref;
use std::sync::{Arc, OnceLock};

use crate::Grid;
use crate::hash::StableHasher;

pub struct LazyGrid {
    w: usize,
    h: usize,
    /// zstd frame of the raw bytes (row-major), when loaded from disk.
    packed: Option<Arc<Vec<u8>>>,
    grid: OnceLock<Grid<u8>>,
    /// Stable hash of the raw bytes.
    hash: u64,
}

pub fn hash_bytes(data: &[u8]) -> u64 {
    let mut h = StableHasher::new();
    h.write(data);
    h.finish()
}

impl LazyGrid {
    /// A decoded raster.
    pub fn new(g: Grid<u8>) -> Self {
        let (w, h, hash) = (g.w, g.h, hash_bytes(&g.data));
        let cell = OnceLock::new();
        let _ = cell.set(g);
        Self { w, h, packed: None, grid: cell, hash }
    }

    /// A compressed raster whose decoded bytes are already known to hash to `hash`.
    pub fn packed(w: usize, h: usize, packed: Vec<u8>, hash: u64) -> Self {
        Self { w, h, packed: Some(Arc::new(packed)), grid: OnceLock::new(), hash }
    }

    pub fn hash(&self) -> u64 {
        self.hash
    }

    pub fn is_decoded(&self) -> bool {
        self.grid.get().is_some()
    }

    /// The compressed bytes, if the raster has not been decoded (lets a save skip a re-encode).
    pub fn packed_bytes(&self) -> Option<&[u8]> {
        if self.is_decoded() { None } else { self.packed.as_deref().map(Vec::as_slice) }
    }
}

impl Deref for LazyGrid {
    type Target = Grid<u8>;

    fn deref(&self) -> &Grid<u8> {
        self.grid.get_or_init(|| {
            let p = self.packed.as_ref().expect("a lazy raster has either data or packed bytes");
            // Verified when the map was loaded, so this cannot fail short of memory corruption.
            let bytes = zstd::decode_all(&p[..]).expect("verified layer decodes");
            Grid::from_vec(self.w, self.h, bytes)
        })
    }
}

impl Clone for LazyGrid {
    fn clone(&self) -> Self {
        Self { w: self.w, h: self.h, packed: self.packed.clone(), grid: self.grid.clone(), hash: self.hash }
    }
}

impl PartialEq for LazyGrid {
    fn eq(&self, other: &Self) -> bool {
        self.w == other.w && self.h == other.h && self.hash == other.hash && **self == **other
    }
}

impl std::fmt::Debug for LazyGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LazyGrid({}x{}, hash {:016x}, decoded {})", self.w, self.h, self.hash, self.is_decoded())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_decodes_to_the_same_raster() {
        let g = Grid::from_vec(3, 2, vec![1u8, 2, 3, 4, 5, 6]);
        let z = zstd::encode_all(&g.data[..], 3).unwrap();
        let lazy = LazyGrid::packed(3, 2, z, hash_bytes(&g.data));
        assert!(!lazy.is_decoded());
        assert_eq!(lazy.get(2, 1), 6);
        assert!(lazy.is_decoded());
        assert_eq!(lazy, LazyGrid::new(g));
    }
}
