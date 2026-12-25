use crate::block::{BlockBehaviour, OnEntityCollisionArgs};
use pepo_data::effect::StatusEffect;
use pepo_macros::pepo_block;
use pepo_util::math::vector3::Vector3;

#[pepo_block(Block::COBWEB)]
pub struct CobwebBlock;

impl BlockBehaviour for CobwebBlock {
    fn on_entity_collision(&self, args: OnEntityCollisionArgs<'_>) {
        let entity = args.entity.get_entity();
        let vec = if let Some(living) = args.entity.get_living_entity()
            && living.has_effect(&StatusEffect::WEAVING)
        {
            Vector3::new(0.5, 0.25, 0.5)
        } else {
            // vanilla writes these as `float`s
            Vector3::new(0.25, f64::from(0.05f32), 0.25)
        };
        entity.slow_movement(args.entity, args.state, vec);
    }
}
