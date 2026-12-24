use crate::pumpkin;
pub use pumpkin::plugin::common::{
    NbtEntry as WitNbtEntry, NbtTag as WitNbtTag, NbtTree as WitNbtTree,
};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_wasm_host_common::state::PluginHostState;

impl pumpkin::plugin::common::Host for PluginHostState {}

pub fn push_wit_nbt_tag(tag: NbtTag, tags: &mut Vec<WitNbtTag>) -> u32 {
    let index = tags.len() as u32;
    tags.push(WitNbtTag::Byte(0));
    let tag = match tag {
        NbtTag::End => WitNbtTag::Compound(Vec::new()),
        NbtTag::Byte(value) => WitNbtTag::Byte(value),
        NbtTag::Short(value) => WitNbtTag::Short(value),
        NbtTag::Int(value) => WitNbtTag::Int(value),
        NbtTag::Long(value) => WitNbtTag::Long(value),
        NbtTag::Float(value) => WitNbtTag::Float(value),
        NbtTag::Double(value) => WitNbtTag::Double(value),
        NbtTag::ByteArray(value) => WitNbtTag::ByteArray(value.into_vec()),
        NbtTag::String(value) => WitNbtTag::StringTag(value.into()),
        NbtTag::List(value) => WitNbtTag::ListTag(
            value
                .into_iter()
                .map(|value| push_wit_nbt_tag(value, tags))
                .collect(),
        ),
        NbtTag::Compound(value) => WitNbtTag::Compound(
            value
                .child_tags
                .into_iter()
                .map(|(key, value)| WitNbtEntry {
                    key: key.into(),
                    value: push_wit_nbt_tag(value, tags),
                })
                .collect(),
        ),
        NbtTag::IntArray(value) => WitNbtTag::IntArray(value),
        NbtTag::LongArray(value) => WitNbtTag::LongArray(value),
    };
    tags[index as usize] = tag;
    index
}

#[must_use]
pub fn to_wit_nbt_tree(tag: NbtTag) -> WitNbtTree {
    let mut tags = Vec::new();
    let root = push_wit_nbt_tag(tag, &mut tags);
    WitNbtTree { root, tags }
}

/// How deeply lists and compounds may be nested, the same limit NBT has elsewhere.
const MAX_NBT_DEPTH: usize = 512;

/// Rebuilds a tag from the flat form a plugin sends. Every entry may be used once, so the
/// result is never larger than what was sent, and nesting is limited to [`MAX_NBT_DEPTH`].
pub fn from_wit_nbt_tree(tree: &WitNbtTree) -> Result<NbtTag, String> {
    fn read_tag(
        index: u32,
        tags: &[WitNbtTag],
        used: &mut [bool],
        depth: usize,
    ) -> Result<NbtTag, String> {
        let Some(tag) = tags.get(index as usize) else {
            return Err(format!("NBT tag index {index} is out of bounds"));
        };
        if depth > MAX_NBT_DEPTH {
            return Err(format!(
                "NBT tags are nested more than {MAX_NBT_DEPTH} levels deep"
            ));
        }
        if std::mem::replace(&mut used[index as usize], true) {
            return Err(format!("NBT tag index {index} is used more than once"));
        }
        let tag = match tag {
            WitNbtTag::Byte(value) => NbtTag::Byte(*value),
            WitNbtTag::Short(value) => NbtTag::Short(*value),
            WitNbtTag::Int(value) => NbtTag::Int(*value),
            WitNbtTag::Long(value) => NbtTag::Long(*value),
            WitNbtTag::Float(value) => NbtTag::Float(*value),
            WitNbtTag::Double(value) => NbtTag::Double(*value),
            WitNbtTag::ByteArray(value) => NbtTag::ByteArray(value.clone().into()),
            WitNbtTag::StringTag(value) => NbtTag::String(value.clone().into()),
            WitNbtTag::ListTag(value) => NbtTag::List(
                value
                    .iter()
                    .map(|value| read_tag(*value, tags, used, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            WitNbtTag::Compound(value) => NbtTag::Compound(NbtCompound {
                child_tags: value
                    .iter()
                    .map(|entry| {
                        read_tag(entry.value, tags, used, depth + 1)
                            .map(|value| (entry.key.clone().into(), value))
                    })
                    .collect::<Result<_, _>>()?,
            }),
            WitNbtTag::IntArray(value) => NbtTag::IntArray(value.clone()),
            WitNbtTag::LongArray(value) => NbtTag::LongArray(value.clone()),
        };
        Ok(tag)
    }

    read_tag(tree.root, &tree.tags, &mut vec![false; tree.tags.len()], 0)
}

#[cfg(test)]
mod nbt_tree_tests {
    use super::{WitNbtTag, WitNbtTree, from_wit_nbt_tree, to_wit_nbt_tree};

    #[test]
    fn a_tree_from_the_server_reads_back() {
        let tree = WitNbtTree {
            root: 0,
            tags: vec![
                WitNbtTag::ListTag(vec![1, 2]),
                WitNbtTag::Int(7),
                WitNbtTag::ListTag(vec![3]),
                WitNbtTag::StringTag("x".to_string()),
            ],
        };
        let tag = from_wit_nbt_tree(&tree).unwrap();
        let again = to_wit_nbt_tree(tag);
        assert_eq!(again.tags.len(), 4);
    }

    #[test]
    fn an_entry_used_twice_is_refused() {
        // Each list holds the next one many times over: small to send, huge when expanded.
        let mut tags: Vec<WitNbtTag> = (1..=20u32)
            .map(|next| WitNbtTag::ListTag(vec![next; 1000]))
            .collect();
        tags.push(WitNbtTag::Int(0));
        assert!(from_wit_nbt_tree(&WitNbtTree { root: 0, tags }).is_err());

        let cycle = WitNbtTree {
            root: 0,
            tags: vec![WitNbtTag::ListTag(vec![0])],
        };
        assert!(from_wit_nbt_tree(&cycle).is_err());

        let out_of_bounds = WitNbtTree {
            root: 5,
            tags: vec![WitNbtTag::Int(0)],
        };
        assert!(from_wit_nbt_tree(&out_of_bounds).is_err());
    }

    #[test]
    fn nesting_is_limited() {
        let chain = |depth: u32| {
            let mut tags: Vec<WitNbtTag> = (1..=depth)
                .map(|next| WitNbtTag::ListTag(vec![next]))
                .collect();
            tags.push(WitNbtTag::Int(0));
            from_wit_nbt_tree(&WitNbtTree { root: 0, tags })
        };
        assert!(chain(100).is_ok());
        assert!(chain(100_000).is_err());
    }
}
