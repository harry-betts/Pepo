//! `StructuresBecomeConfiguredFix` (2970): 1.18 and 1.18.1 name the structures of a chunk by their feature
//! (`village`); since 1.18.2 by their configured structure, picked from the chunk's biomes (`minecraft:village_desert`).

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::nbt;

type Variant = (&'static [&'static str], &'static str);

const OCEANS: &[&str] = &[
    "deep_frozen_ocean",
    "deep_cold_ocean",
    "deep_ocean",
    "deep_lukewarm_ocean",
    "frozen_ocean",
    "ocean",
    "cold_ocean",
    "lukewarm_ocean",
    "warm_ocean",
];
const BADLANDS: &[&str] = &["badlands", "eroded_badlands", "wooded_badlands"];

/// The configured structures of a feature that depend on the biome, and the one without a match.
fn conversion(feature: &str) -> Option<(&'static [Variant], &'static str)> {
    const VILLAGE: &[Variant] = &[
        (&["desert"], "village_desert"),
        (&["savanna"], "village_savanna"),
        (&["snowy_plains"], "village_snowy"),
        (&["taiga"], "village_taiga"),
    ];
    const RUINED_PORTAL: &[Variant] = &[
        (&["desert"], "ruined_portal_desert"),
        (
            &[
                "badlands",
                "eroded_badlands",
                "wooded_badlands",
                "windswept_hills",
                "windswept_forest",
                "windswept_gravelly_hills",
                "savanna_plateau",
                "windswept_savanna",
                "stony_shore",
                "meadow",
                "frozen_peaks",
                "jagged_peaks",
                "stony_peaks",
                "snowy_slopes",
            ],
            "ruined_portal_mountain",
        ),
        (
            &["bamboo_jungle", "jungle", "sparse_jungle"],
            "ruined_portal_jungle",
        ),
        (OCEANS, "ruined_portal_ocean"),
    ];
    Some(match feature {
        "mineshaft" => (&[(BADLANDS, "mineshaft_mesa")], "mineshaft"),
        "shipwreck" => (
            &[(&["beach", "snowy_beach"], "shipwreck_beached")],
            "shipwreck",
        ),
        "ocean_ruin" => (
            &[(
                &["warm_ocean", "lukewarm_ocean", "deep_lukewarm_ocean"],
                "ocean_ruin_warm",
            )],
            "ocean_ruin_cold",
        ),
        "village" => (VILLAGE, "village_plains"),
        "ruined_portal" => (RUINED_PORTAL, "ruined_portal"),
        "pillager_outpost" => (&[], "pillager_outpost"),
        "mansion" => (&[], "mansion"),
        "jungle_pyramid" => (&[], "jungle_pyramid"),
        "desert_pyramid" => (&[], "desert_pyramid"),
        "igloo" => (&[], "igloo"),
        "swamp_hut" => (&[], "swamp_hut"),
        "stronghold" => (&[], "stronghold"),
        "monument" => (&[], "monument"),
        "fortress" => (&[], "fortress"),
        "endcity" => (&[], "end_city"),
        "buried_treasure" => (&[], "buried_treasure"),
        "nether_fossil" => (&[], "nether_fossil"),
        "bastion_remnant" => (&[], "bastion_remnant"),
        _ => return None,
    })
}

/// The configured structure `name` (any case) stands for in this chunk.
fn configured(name: &str, chunk: &NbtCompound) -> Option<String> {
    let (variants, fallback) = conversion(&name.to_lowercase())?;
    // how many section palettes name a biome of each variant, in first seen order
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for section in chunk.get_list("sections").unwrap_or_default() {
        let palette = match section {
            NbtTag::Compound(section) => section
                .get_compound("biomes")
                .and_then(|biomes| biomes.get_list("palette")),
            _ => None,
        };
        for biome in palette.unwrap_or_default() {
            let NbtTag::String(biome) = biome else {
                continue;
            };
            let Some(biome) = biome.strip_prefix("minecraft:") else {
                continue;
            };
            let Some((_, structure)) = variants.iter().find(|(biomes, _)| biomes.contains(&biome))
            else {
                continue;
            };
            match counts.iter_mut().find(|(s, _)| s == structure) {
                Some((_, count)) => *count += 1,
                None => counts.push((structure, 1)),
            }
        }
    }
    let mut best = (fallback, 0);
    for (structure, count) in counts {
        if count > best.1 {
            best = (structure, count);
        }
    }
    Some(format!("minecraft:{}", best.0))
}

pub(super) fn fix(chunk: &mut NbtCompound) {
    let Some(mut structures) = nbt::take_compound(chunk, "structures") else {
        return;
    };
    if let Some(starts) = nbt::take_compound(&mut structures, "starts") {
        let mut out = NbtCompound::new();
        for (key, tag) in starts.child_tags {
            let NbtTag::Compound(mut start) = tag else {
                continue;
            };
            if start.get_string("id").unwrap_or("INVALID") == "INVALID" {
                continue;
            }
            let Some(name) = configured(&key, chunk) else {
                tracing::warn!("Old chunk names an unknown structure: {key}");
                continue;
            };
            start.put_string("id", name.clone());
            if !out.child_tags.contains_key(name.as_str()) {
                out.put_compound(&name, start);
            }
        }
        structures.put_compound("starts", out);
    }
    if let Some(references) = nbt::take_compound(&mut structures, "References") {
        let mut out: Vec<(String, Vec<i64>)> = Vec::new();
        for (key, tag) in references.child_tags {
            let NbtTag::LongArray(mut chunks) = tag else {
                continue;
            };
            if chunks.is_empty() {
                continue;
            }
            let Some(name) = configured(&key, chunk) else {
                tracing::warn!("Old chunk references an unknown structure: {key}");
                continue;
            };
            match out.iter_mut().find(|(n, _)| *n == name) {
                Some((_, all)) => all.append(&mut chunks),
                None => out.push((name, chunks)),
            }
        }
        let mut compound = NbtCompound::new();
        for (name, chunks) in out {
            compound.put(&name, NbtTag::LongArray(chunks));
        }
        structures.put_compound("References", compound);
    }
    chunk.put_compound("structures", structures);
}
