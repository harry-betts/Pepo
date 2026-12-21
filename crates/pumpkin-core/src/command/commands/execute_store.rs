//! `execute store (result | success) (score | bossbar | storage | entity | block) ...`
//!
//! Each branch redirects back to `execute` after adding a result callback to the command source: when the
//! rest of the chain finishes, the callback receives `(success, result)` and writes the chosen value
//! (`result`, or 1/0 for `success`) into the target. NBT targets multiply the value by `scale` and convert it
//! to the requested numeric tag type (vanilla casts: byte/short/int/long truncating, float/double exact).

use std::sync::Arc;

use pumpkin_nbt::tag::NbtTag;

use crate::command::argument_builder::{
    ArgumentBuilder, LiteralArgumentBuilder, argument, literal,
};
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::argument_types::core::double::DoubleArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::argument_types::nbt_path::NbtPath;
use crate::command::argument_types::nbt_path::NbtPathArgumentType;
use crate::command::argument_types::objective::ObjectiveArgumentType;
use crate::command::argument_types::score_holder::ScoreHolderArgumentType;
use crate::command::commands::bossbar::BossbarIdArgumentType;
use crate::command::commands::data::TargetKind;
use crate::command::context::command_context::CommandContext;
use crate::command::node::{RedirectModifier, RedirectModifierResult, Redirection};
use pumpkin_command::source::{ResultValueTaker, ReturnValue, ReturnValueCallable};

#[derive(Clone, Copy)]
enum NumType {
    Byte,
    Short,
    Int,
    Long,
    Float,
    Double,
}

impl NumType {
    const ALL: [(&'static str, Self); 6] = [
        ("byte", Self::Byte),
        ("short", Self::Short),
        ("int", Self::Int),
        ("long", Self::Long),
        ("float", Self::Float),
        ("double", Self::Double),
    ];

    fn tag(self, value: i32, scale: f64) -> NbtTag {
        let v = f64::from(value) * scale;
        match self {
            Self::Byte => NbtTag::Byte(v as i32 as i8),
            Self::Short => NbtTag::Short(v as i32 as i16),
            Self::Int => NbtTag::Int(v as i32),
            Self::Long => NbtTag::Long(v as i64),
            Self::Float => NbtTag::Float(v as f32),
            Self::Double => NbtTag::Double(v),
        }
    }
}

fn pick(value: ReturnValue, store_result: bool) -> i32 {
    if store_result {
        value.result_value()
    } else {
        i32::from(value.success_value())
    }
}

struct FnCallback<F: Fn(ReturnValue) + Send + Sync>(F);

impl<F: Fn(ReturnValue) + Send + Sync> ReturnValueCallable for FnCallback<F> {
    fn call(&self, value: ReturnValue) {
        (self.0)(value);
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature matches its siblings"
)]
fn with_callback(
    context: &CommandContext,
    callback: impl Fn(ReturnValue) + Send + Sync + 'static,
) -> RedirectModifierResult {
    let taker = ResultValueTaker(vec![Arc::new(FnCallback(callback))]);
    let source = context
        .source
        .as_ref()
        .clone()
        .merge_command_result_taker(&taker);
    Ok(vec![Arc::new(source)])
}

fn modifier(
    f: impl Fn(&CommandContext) -> RedirectModifierResult + Send + Sync + 'static,
) -> RedirectModifier {
    RedirectModifier::Custom(Arc::new(f))
}

/// `<target> <path> (byte|short|int|long|float|double) <scale>` below an NBT-capable target argument.
fn nbt_branch<B: ArgumentBuilder>(target_arg: B, kind: TargetKind, store_result: bool) -> B {
    let mut path_node = argument("path", NbtPathArgumentType);
    for (name, num) in NumType::ALL {
        path_node = path_node.then(literal(name).then(
            argument("scale", DoubleArgumentType::any()).redirect_with_modifier(
                Redirection::Root,
                modifier(move |ctx| {
                    let accessor = kind.access(ctx, "target")?;
                    let path = ctx.get_argument::<NbtPath>("path")?.clone();
                    let scale = DoubleArgumentType::get(ctx, "scale")?;
                    with_callback(ctx, move |value| {
                        let tag = num.tag(pick(value, store_result), scale);
                        if let Ok(data) = accessor.get_data() {
                            let mut root = NbtTag::Compound(data);
                            if path.set(&mut root, tag).is_ok()
                                && let NbtTag::Compound(c) = root
                            {
                                // Like vanilla, a target that rejects the write (e.g. players) is ignored.
                                let _ = accessor.set_data(&c);
                            }
                        }
                    })
                }),
            ),
        ));
    }
    target_arg.then(path_node)
}

fn score_branch(store_result: bool) -> LiteralArgumentBuilder {
    literal("score").then(argument("targets", ScoreHolderArgumentType::Multiple).then(
        argument("objective", ObjectiveArgumentType).redirect_with_modifier(
            Redirection::Root,
            modifier(move |ctx| {
                let holders = ScoreHolderArgumentType::get_score_holders(ctx, "targets")?;
                let objective = ObjectiveArgumentType::get(ctx, "objective")?.to_string();
                let world = ctx.world().clone();
                with_callback(ctx, move |value| {
                    let v = pick(value, store_result);
                    let mut sb = world
                        .scoreboard
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    for h in &holders {
                        sb.set_score_value_with_display_name(
                            &world,
                            h.name.clone(),
                            objective.clone(),
                            v,
                            h.score_display_name.clone(),
                        );
                    }
                })
            }),
        ),
    ))
}

fn bossbar_branch(store_result: bool) -> LiteralArgumentBuilder {
    let make = |max: bool| {
        modifier(move |ctx| {
            let id = BossbarIdArgumentType::get(ctx, "id")?;
            let server = ctx.source.server().clone();
            with_callback(ctx, move |value| {
                let v = pick(value, store_result);
                let mut bars = server
                    .bossbars
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let _ = if max {
                    bars.update_max(&server, id.clone(), v)
                } else {
                    bars.update_value(&server, id.clone(), v)
                };
            })
        })
    };
    literal("bossbar").then(
        argument("id", BossbarIdArgumentType)
            .then(literal("value").redirect_with_modifier(Redirection::Root, make(false)))
            .then(literal("max").redirect_with_modifier(Redirection::Root, make(true))),
    )
}

/// The `store` literal with its `result` and `success` children.
pub(super) fn store_node() -> LiteralArgumentBuilder {
    let mut node = literal("store");
    for (mode, store_result) in [("result", true), ("success", false)] {
        node = node.then(
            literal(mode)
                .then(score_branch(store_result))
                .then(bossbar_branch(store_result))
                .then(literal("storage").then(nbt_branch(
                    argument("target", IdentifierArgumentType),
                    TargetKind::Storage,
                    store_result,
                )))
                .then(literal("entity").then(nbt_branch(
                    argument("target", EntityArgumentType::Entity),
                    TargetKind::Entity,
                    store_result,
                )))
                .then(literal("block").then(nbt_branch(
                    argument("target", BlockPosArgumentType),
                    TargetKind::Block,
                    store_result,
                ))),
        );
    }
    node
}
