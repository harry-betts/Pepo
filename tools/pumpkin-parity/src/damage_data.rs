use pumpkin_data::damage::{DamageEffects, DamageScaling, DamageType, DeathMessageType};
use std::io::Write;

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let Some(d) = DamageType::from_name(t[1]) else {
            writeln!(out, "<unknown damage type>").unwrap();
            continue;
        };
        let scaling = match d.scaling {
            DamageScaling::Never => "NEVER",
            DamageScaling::WhenCausedByLivingNonPlayer => "WHEN_CAUSED_BY_LIVING_NON_PLAYER",
            DamageScaling::Always => "ALWAYS",
        };
        let effects = match d.effects {
            None | Some(DamageEffects::Hurt) => "HURT",
            Some(DamageEffects::Thorns) => "THORNS",
            Some(DamageEffects::Drowning) => "DROWNING",
            Some(DamageEffects::Burning) => "BURNING",
            Some(DamageEffects::Poking) => "POKING",
            Some(DamageEffects::Freezing) => "FREEZING",
        };
        let dmt = match d.death_message_type {
            DeathMessageType::Default => "DEFAULT",
            DeathMessageType::FallVariants => "FALL_VARIANTS",
            DeathMessageType::IntentionalGameDesign => "INTENTIONAL_GAME_DESIGN",
        };
        writeln!(
            out,
            "{}|0x{:08x}|{}|{}|{}",
            d.message_id,
            d.exhaustion.to_bits(),
            scaling,
            effects,
            dmt
        )
        .unwrap();
    }
}
