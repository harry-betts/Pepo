//! Compact block storage of a [`ProtoChunk`](super::proto_chunk::ProtoChunk).
//!
//! Generation writes blocks randomly, so a section being worked on is a flat `u16` cube (8 KiB). Once a
//! stage returns, [`ProtoBlocks::compact`] folds every cube that was touched into a uniform value, a 4-bit
//! indexed cube (2 KiB + palette) or an 8-bit indexed cube (4 KiB + palette). Reads work on every form; the
//! first write to a compact section expands it again. The ring of chunks around the loaded area is kept in
//! this form for as long as neighbours may still read it.

use pumpkin_data::BlockStateId;
use std::sync::Arc;

const VOLUME: usize = 4096;

#[derive(Clone)]
enum Section {
    /// Every block of the section is this state (also the representation of an absent section).
    Uniform(BlockStateId),
    /// Flat cube being generated into.
    Dense(Box<[BlockStateId; VOLUME]>),
    /// Palette of at most 16 entries, two 4-bit indices per byte.
    Packed4(Arc<Packed>),
    /// Palette of at most 256 entries, one byte per block.
    Packed8(Arc<Packed>),
}

#[derive(Clone)]
struct Packed {
    palette: Box<[BlockStateId]>,
    data: Box<[u8]>,
}

/// Packed sections are shared between clones (a clone costs one reference count per section); the first write
/// to a section turns the writer's copy into its own flat cube.
#[derive(Clone)]
pub struct ProtoBlocks {
    sections: Vec<Section>,
}

impl ProtoBlocks {
    pub(crate) const fn new() -> Self {
        Self {
            sections: Vec::new(),
        }
    }

    /// Number of blocks covered by materialised sections (the highest section ever written, plus one).
    #[inline]
    pub(crate) const fn populated_len(&self) -> usize {
        self.sections.len() * VOLUME
    }

    #[inline]
    pub(crate) fn get(&self, index: usize) -> BlockStateId {
        let Some(section) = self.sections.get(index / VOLUME) else {
            return BlockStateId::AIR;
        };
        let i = index % VOLUME;
        match section {
            Section::Uniform(v) => *v,
            Section::Dense(cube) => cube[i],
            Section::Packed4(p) => {
                let byte = p.data[i >> 1];
                p.palette[usize::from(if i & 1 == 0 { byte & 15 } else { byte >> 4 })]
            }
            Section::Packed8(p) => p.palette[usize::from(p.data[i])],
        }
    }

    /// Sets a block, returns false when it was already that value (nothing changed).
    #[inline]
    pub(crate) fn set(&mut self, index: usize, value: BlockStateId) -> bool {
        let section_index = index / VOLUME;
        // The common case while generating: the section already is a flat cube.
        if let Some(Section::Dense(cube)) = self.sections.get_mut(section_index) {
            let slot = &mut cube[index % VOLUME];
            let changed = *slot != value;
            *slot = value;
            return changed;
        }
        if section_index >= self.sections.len() {
            if value == BlockStateId::AIR {
                return false;
            }
            self.sections
                .resize_with(section_index + 1, || Section::Uniform(BlockStateId::AIR));
        }
        if self.get(index) == value {
            return false;
        }
        let section = &mut self.sections[section_index];
        if !matches!(section, Section::Dense(_)) {
            *section = Section::Dense(expand(section));
        }
        let Section::Dense(cube) = section else {
            unreachable!()
        };
        cube[index % VOLUME] = value;
        true
    }

    /// Folds every flat cube into the smallest representation.
    pub(crate) fn compact(&mut self) {
        for section in &mut self.sections {
            if let Section::Dense(cube) = section
                && let Some(packed) = pack(cube)
            {
                *section = packed;
            }
        }
        self.sections.shrink_to_fit();
        // Trailing air sections carry no information.
        while matches!(self.sections.last(), Some(Section::Uniform(v)) if *v == BlockStateId::AIR) {
            self.sections.pop();
        }
    }

    /// Calls `f(index, value)` for every block of `self` that differs from `base`, in ascending index order. Sections
    /// that still share storage with `base` (never written) are skipped without looking at their blocks; the flat cubes
    /// that writes expanded are compared against the base section without a lookup per block.
    pub(crate) fn for_each_diff(&self, base: &Self, mut f: impl FnMut(usize, BlockStateId)) {
        for (si, section) in self.sections.iter().enumerate() {
            let base_section = base.sections.get(si);
            match (section, base_section) {
                (Section::Packed4(a), Some(Section::Packed4(b)))
                | (Section::Packed8(a), Some(Section::Packed8(b)))
                    if Arc::ptr_eq(a, b) =>
                {
                    continue;
                }
                (Section::Uniform(a), Some(Section::Uniform(b))) if a == b => continue,
                (Section::Uniform(a), None) if *a == BlockStateId::AIR => continue,
                _ => {}
            }
            let start = si * VOLUME;
            let Section::Dense(cube) = section else {
                for i in 0..VOLUME {
                    let v = self.get(start + i);
                    if v != base.get(start + i) {
                        f(start + i, v);
                    }
                }
                continue;
            };
            match base_section {
                None => {
                    for (i, &v) in cube.iter().enumerate() {
                        if v != BlockStateId::AIR {
                            f(start + i, v);
                        }
                    }
                }
                Some(Section::Uniform(b)) => {
                    for (i, &v) in cube.iter().enumerate() {
                        if v != *b {
                            f(start + i, v);
                        }
                    }
                }
                Some(Section::Dense(b)) => {
                    for (i, (&v, &o)) in cube.iter().zip(b.iter()).enumerate() {
                        if v != o {
                            f(start + i, v);
                        }
                    }
                }
                Some(Section::Packed4(p)) => {
                    for (i, &v) in cube.iter().enumerate() {
                        let byte = p.data[i >> 1];
                        let index = if i & 1 == 0 { byte & 15 } else { byte >> 4 };
                        if v != p.palette[usize::from(index)] {
                            f(start + i, v);
                        }
                    }
                }
                Some(Section::Packed8(p)) => {
                    for (i, &v) in cube.iter().enumerate() {
                        if v != p.palette[usize::from(p.data[i])] {
                            f(start + i, v);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        self.sections.capacity() * size_of::<Section>()
            + self
                .sections
                .iter()
                .map(|s| match s {
                    Section::Uniform(_) => 0,
                    Section::Dense(_) => VOLUME * 2,
                    Section::Packed4(p) | Section::Packed8(p) => p.palette.len() * 2 + p.data.len(),
                })
                .sum::<usize>()
    }
}

fn expand(section: &Section) -> Box<[BlockStateId; VOLUME]> {
    let mut cube: Box<[BlockStateId; VOLUME]> = vec![BlockStateId::AIR; VOLUME]
        .into_boxed_slice()
        .try_into()
        .unwrap_or_else(|_| unreachable!());
    match section {
        Section::Uniform(v) => cube.fill(*v),
        Section::Dense(src) => cube.copy_from_slice(&src[..]),
        Section::Packed4(p) => {
            for (i, out) in cube.iter_mut().enumerate() {
                let byte = p.data[i >> 1];
                *out = p.palette[usize::from(if i & 1 == 0 { byte & 15 } else { byte >> 4 })];
            }
        }
        Section::Packed8(p) => {
            for (out, &idx) in cube.iter_mut().zip(p.data.iter()) {
                *out = p.palette[usize::from(idx)];
            }
        }
    }
    cube
}

fn pack(cube: &[BlockStateId; VOLUME]) -> Option<Section> {
    let mut palette: Vec<BlockStateId> = Vec::with_capacity(16);
    let mut indices = [0u8; VOLUME];
    // Runs are common, so remember the last lookup.
    let mut last = (cube[0], 0u8);
    palette.push(cube[0]);
    for (i, &v) in cube.iter().enumerate() {
        let idx = if v == last.0 {
            last.1
        } else {
            let found = palette.iter().position(|&p| p == v);
            let idx = if let Some(f) = found {
                f
            } else {
                if palette.len() == 256 {
                    return None;
                }
                palette.push(v);
                palette.len() - 1
            };
            last = (v, idx as u8);
            idx as u8
        };
        indices[i] = idx;
    }
    if palette.len() == 1 {
        return Some(Section::Uniform(palette[0]));
    }
    let palette = palette.into_boxed_slice();
    if palette.len() <= 16 {
        let mut data = vec![0u8; VOLUME / 2].into_boxed_slice();
        for (pair, out) in indices.as_chunks::<2>().0.iter().zip(data.iter_mut()) {
            *out = pair[0] | (pair[1] << 4);
        }
        Some(Section::Packed4(Arc::new(Packed { palette, data })))
    } else {
        Some(Section::Packed8(Arc::new(Packed {
            palette,
            data: indices.to_vec().into_boxed_slice(),
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(v: u16) -> BlockStateId {
        BlockStateId::new_or_air(v)
    }

    #[test]
    fn roundtrip_all_representations() {
        for distinct in [1u16, 2, 16, 17, 200, 256, 300] {
            let mut b = ProtoBlocks::new();
            let mut expect = vec![BlockStateId::AIR; VOLUME * 3];
            for i in 0..VOLUME {
                let v = id(1 + (i as u16 * 7) % distinct);
                let idx = VOLUME + i;
                b.set(idx, v);
                expect[idx] = v;
            }
            assert_eq!(b.populated_len(), VOLUME * 2);
            for round in 0..2 {
                b.compact();
                for (i, e) in expect.iter().enumerate() {
                    assert_eq!(b.get(i), *e, "distinct {distinct} round {round} idx {i}");
                }
                // write into compact sections, including a brand new section
                b.set(VOLUME + 5, id(999));
                expect[VOLUME + 5] = id(999);
                b.set(2 * VOLUME + 1, id(3));
                expect[2 * VOLUME + 1] = id(3);
            }
        }
    }

    #[test]
    fn uniform_and_trailing_air() {
        let mut b = ProtoBlocks::new();
        assert!(!b.set(10, BlockStateId::AIR));
        b.set(2 * VOLUME, id(5));
        b.set(2 * VOLUME, BlockStateId::AIR);
        b.compact();
        assert_eq!(b.populated_len(), 0);
        assert_eq!(b.get(2 * VOLUME), BlockStateId::AIR);
    }
}
