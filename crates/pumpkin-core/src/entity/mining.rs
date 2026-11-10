//! Player block-breaking speed, mirroring vanilla `Player.getDestroySpeed(BlockState)` once the tool's
//! own speed for the block is known (see `tools/parity/harnesses/mining.py`).

/// Combines the held item's mining speed with the player's attributes and status effects.
///
/// * `item_speed`: `ItemStack.getDestroySpeed(state)` (1.0 for no tool)
/// * `mining_efficiency`: value of the `mining_efficiency` attribute, only added when the tool is faster than 1
/// * `dig_speed_amplifier`: strongest of Haste/Conduit Power, if any is active
/// * `fatigue_amplifier`: Mining Fatigue amplifier, if active
/// * `block_break_speed`: value of the `block_break_speed` attribute
/// * `submerged_mining_speed`: value of the `submerged_mining_speed` attribute when the eyes are in water
#[must_use]
pub fn player_destroy_speed(
    item_speed: f32,
    mining_efficiency: f64,
    dig_speed_amplifier: Option<i32>,
    fatigue_amplifier: Option<i32>,
    block_break_speed: f64,
    submerged_mining_speed: Option<f64>,
    on_ground: bool,
) -> f32 {
    let mut speed = item_speed;
    if speed > 1.0 {
        speed += mining_efficiency as f32;
    }
    if let Some(amp) = dig_speed_amplifier {
        // Separate multiply and add (no fused multiply-add) like the JVM.
        speed *= 1.0 + (amp.wrapping_add(1) as f32) * 0.2;
    }
    if let Some(amp) = fatigue_amplifier {
        // Vanilla uses Math.pow(0.3, amplifier + 1).
        speed *= 0.3_f64.powf(f64::from(amp.wrapping_add(1))) as f32;
    }
    speed *= block_break_speed as f32;
    if let Some(submerged) = submerged_mining_speed {
        speed *= submerged as f32;
    }
    if !on_ground {
        speed /= 5.0;
    }
    speed
}

/// `BlockState.getDestroyProgress`: damage dealt per tick (`destroy_speed / hardness / 30 or 100`).
#[must_use]
pub fn destroy_progress(destroy_speed: f32, hardness: f32, correct_tool_for_drops: bool) -> f32 {
    if hardness == -1.0 {
        return 0.0;
    }
    let divisor = if correct_tool_for_drops { 30 } else { 100 };
    destroy_speed / hardness / divisor as f32
}
