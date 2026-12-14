use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use std::sync::Mutex;

use super::BlockEntity;

pub struct CopperGolemStatueBlockEntity {
    pub position: BlockPos,
    pub custom_name: Mutex<Option<String>>,
}

impl BlockEntity for CopperGolemStatueBlockEntity {
    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn from_nbt(nbt: &pumpkin_nbt::compound::NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        // Vanilla keeps the name of the golem as the `custom_name` data component of the block entity (it has no
        // fields of its own). `custom_name` / `CustomName` are what older Pumpkin worlds hold.
        let custom_name = nbt
            .get_compound("components")
            .and_then(|c| c.get("minecraft:custom_name"))
            .and_then(|tag| match tag {
                pumpkin_nbt::tag::NbtTag::Compound(c) => c.get_string("text"),
                other => other.extract_string(),
            })
            .or_else(|| nbt.get_string("custom_name"))
            .or_else(|| nbt.get_string("CustomName"))
            .map(ToString::to_string);
        Self {
            position,
            custom_name: Mutex::new(custom_name),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        if let Ok(name) = self.custom_name.lock()
            && let Some(name) = name.as_ref()
        {
            let mut components = NbtCompound::new();
            components.put_string("minecraft:custom_name", name.clone());
            nbt.put_compound("components", components);
        }
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        // vanilla does not override `getUpdateTag`: the update tag is empty
        Some(NbtCompound::new())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl CopperGolemStatueBlockEntity {
    pub const ID: &'static str = "minecraft:copper_golem_statue";
    #[must_use]
    pub const fn new(position: BlockPos) -> Self {
        Self {
            position,
            custom_name: Mutex::new(None),
        }
    }
}
