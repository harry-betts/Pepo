//! Enchanting table power: `EnchantingTableBlock.BOOKSHELF_OFFSETS` / `isValidBookShelf` (26.3).
//!
//! The 32 offsets are the outer ring of the 5x5 square around the table at heights 0 and 1 (`|x| == 2 || |z| == 2`);
//! an offset counts when its block is in `#enchantment_power_provider` and the block at `(x / 2, y, z / 2)` (Java
//! integer division, truncating towards zero) is in `#enchantment_power_transmitter`.

use pumpkin_data::Block;
use pumpkin_data::tag::{Block as BlockTag, Taggable};

/// Offsets of `EnchantingTableBlock.BOOKSHELF_OFFSETS` (order of `BlockPos.betweenClosedStream(-2,0,-2, 2,1,2)`).
#[must_use]
pub fn bookshelf_offsets() -> Vec<(i32, i32, i32)> {
    let mut out = Vec::with_capacity(32);
    for x in -2..=2i32 {
        for y in 0..=1i32 {
            for z in -2..=2i32 {
                if x.abs() == 2 || z.abs() == 2 {
                    out.push((x, y, z));
                }
            }
        }
    }
    out
}

/// `EnchantingTableBlock.isValidBookShelf` for one offset; `block_at` answers the block at an offset from the table.
pub fn is_valid_bookshelf(
    block_at: &impl Fn(i32, i32, i32) -> &'static Block,
    off: (i32, i32, i32),
) -> bool {
    block_at(off.0, off.1, off.2).has_tag(&BlockTag::MINECRAFT_ENCHANTMENT_POWER_PROVIDER)
        && block_at(off.0 / 2, off.1, off.2 / 2)
            .has_tag(&BlockTag::MINECRAFT_ENCHANTMENT_POWER_TRANSMITTER)
}

/// Number of valid bookshelf positions (uncapped: `EnchantmentHelper.getEnchantmentCost` caps it at 15).
pub fn count_bookshelves(block_at: &impl Fn(i32, i32, i32) -> &'static Block) -> i32 {
    bookshelf_offsets()
        .into_iter()
        .filter(|o| is_valid_bookshelf(block_at, *o))
        .count() as i32
}
