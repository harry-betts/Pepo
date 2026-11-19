use pumpkin_data::packet::clientbound::play::PLACE_GHOST_RECIPE;
use pumpkin_macros::java_packet;

use crate::{ClientPacket, ser::NetworkWriteExt};
use pumpkin_util::version::JavaMinecraftVersion;

#[java_packet(PLACE_GHOST_RECIPE)]
pub struct CPlaceGhostRecipe<'a> {
    pub window_id: u8,
    pub recipe_id: &'a str,
}

impl<'a> CPlaceGhostRecipe<'a> {
    #[must_use]
    pub const fn new(window_id: u8, recipe_id: &'a str) -> Self {
        Self {
            window_id,
            recipe_id,
        }
    }
}

impl ClientPacket for CPlaceGhostRecipe<'_> {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        write.write_container_id(&crate::VarInt(i32::from(self.window_id)), version)?;
        write.write_string(self.recipe_id)?;
        Ok(())
    }
}

/// Vanilla `ClientboundPlaceGhostRecipePacket` (1.21.2+): container id plus the full `RecipeDisplay`.
#[java_packet(PLACE_GHOST_RECIPE)]
pub struct CPlaceGhostRecipeDisplay<'a> {
    pub window_id: u8,
    pub display: super::recipe_book_add::GhostRecipeDisplay<'a>,
}

impl ClientPacket for CPlaceGhostRecipeDisplay<'_> {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        write.write_container_id(&crate::VarInt(i32::from(self.window_id)), version)?;
        super::recipe_book_add::write_ghost_recipe_display(&mut write, &self.display, *version)
    }
}
