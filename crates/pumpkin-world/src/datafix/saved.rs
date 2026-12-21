//! Saved data (`data/*.dat`): the fixes of the files Pumpkin reads.

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::nbt::{
    block_pos, for_each_compound, rename, take, take_compound, take_number, take_string, xyz,
};
use super::text;

/// `ScoreboardDisplaySlotFix` (3566) and the text components of objectives and teams.
pub(super) fn scoreboard(data: &mut NbtCompound, v: i32) {
    if v < 3566
        && let Some(old) = take_compound(data, "DisplaySlots")
    {
        const TEAM: [&str; 16] = [
            "black",
            "dark_blue",
            "dark_green",
            "dark_aqua",
            "dark_red",
            "dark_purple",
            "gold",
            "gray",
            "dark_gray",
            "blue",
            "green",
            "aqua",
            "red",
            "light_purple",
            "yellow",
            "white",
        ];
        let mut slots = NbtCompound::new();
        for (key, value) in old.child_tags {
            let index = key
                .strip_prefix("slot_")
                .and_then(|i| i.parse::<usize>().ok());
            let name = match index {
                Some(0) => "list".to_string(),
                Some(1) => "sidebar".to_string(),
                Some(2) => "below_name".to_string(),
                Some(i) if i < 19 => format!("sidebar.team.{}", TEAM[i - 3]),
                _ => key.to_string(),
            };
            slots.put(&name, value);
        }
        data.put_compound("DisplaySlots", slots);
    }
    for_each_compound(data, "Objectives", |o| text::fix_key(o, "DisplayName", v));
    for_each_compound(data, "PlayerScores", |s| text::fix_key(s, "display", v));
    for_each_compound(data, "Teams", |t| {
        for key in ["DisplayName", "MemberNamePrefix", "MemberNameSuffix"] {
            text::fix_key(t, key, v);
        }
    });
}

/// `RandomSequenceSettingsFix` (3565): the sequences move below `sequences`.
pub(super) fn random_sequences(data: &mut NbtCompound, v: i32) {
    if v >= 3565 || data.has("sequences") {
        return;
    }
    let sequences = std::mem::take(data);
    data.put_compound("sequences", sequences);
}

/// `RaidRenamesDataFix` (4309).
pub(super) fn raids(data: &mut NbtCompound, v: i32) {
    if v >= 4309 {
        return;
    }
    rename(data, "Raids", "raids");
    rename(data, "Tick", "tick");
    rename(data, "NextAvailableID", "next_id");
    for_each_compound(data, "raids", |raid| {
        if let Some(center) = xyz(raid, "CX", "CY", "CZ") {
            for key in ["CX", "CY", "CZ"] {
                take(raid, key);
            }
            raid.put("center", center);
        }
        for (from, to) in [
            ("Id", "id"),
            ("Started", "started"),
            ("Active", "active"),
            ("TicksActive", "ticks_active"),
            ("BadOmenLevel", "raid_omen_level"),
            ("GroupsSpawned", "groups_spawned"),
            ("PreRaidTicks", "cooldown_ticks"),
            ("PostRaidTicks", "post_raid_ticks"),
            ("TotalHealth", "total_health"),
            ("NumGroups", "group_count"),
            ("Status", "status"),
            ("HeroesOfTheVillage", "heroes_of_the_village"),
        ] {
            rename(raid, from, to);
        }
    });
}

/// `MapBannerBlockPosFormatFix` (3807), `BlockPosFormatAndRenamesFix` (3813).
pub(super) fn map(data: &mut NbtCompound, v: i32) {
    for_each_compound(data, "banners", |banner| {
        if v < 3807 {
            block_pos(banner, "Pos", "pos");
            rename(banner, "Color", "color");
            rename(banner, "Name", "name");
        }
        text::fix_key(banner, "name", v);
    });
    if v < 3813 {
        for_each_compound(data, "frames", |frame| {
            block_pos(frame, "Pos", "pos");
            rename(frame, "Rotation", "rotation");
            rename(frame, "EntityId", "entity_id");
        });
    }
}

/// `ForcedChunkToTicketFix` (4297), `ChunkTicketUnpackPosFix` (4309).
pub(super) fn tickets(data: &mut NbtCompound, v: i32) {
    if v < 4297
        && let Some(NbtTag::LongArray(forced)) = take(data, "Forced")
    {
        let tickets = forced
            .iter()
            .map(|&packed| {
                let mut ticket = NbtCompound::new();
                ticket.put_string("type", "minecraft:forced".to_string());
                ticket.put_int("level", 31);
                ticket.put_long("ticks_left", 0);
                ticket.put_long("chunk_pos", packed);
                NbtTag::Compound(ticket)
            })
            .collect();
        data.put_list("tickets", tickets);
    }
    if v < 4309 {
        for_each_compound(data, "tickets", |ticket| {
            if let Some(NbtTag::Long(packed)) = ticket.get("chunk_pos") {
                let packed = *packed;
                ticket.put(
                    "chunk_pos",
                    NbtTag::IntArray(vec![packed as i32, (packed >> 32) as i32]),
                );
            }
        });
    }
}

/// Custom boss bars: their names are text components.
pub(super) fn boss_events(data: &mut NbtCompound, v: i32) {
    for tag in data.child_tags.values_mut() {
        if let NbtTag::Compound(bar) = tag {
            text::fix_key(bar, "Name", v);
        }
    }
}

/// `LevelDatToSavedDataPreparationFix`: the dragon fight of `level.dat`.
pub(super) fn dragon_fight(mut old: NbtCompound) -> NbtCompound {
    for (from, to) in [
        ("DragonKilled", "dragon_killed"),
        ("PreviouslyKilled", "previously_killed"),
        ("NeedsStateScanning", "needs_state_scanning"),
        ("Gateways", "gateways"),
        ("Dragon", "dragon_uuid"),
    ] {
        rename(&mut old, from, to);
    }
    // a `{X,Y,Z}` compound before 1.20.5, an int array after
    rename(&mut old, "ExitPortalLocation", "exit_portal_location");
    block_pos(&mut old, "exit_portal_location", "exit_portal_location");
    if take_number(&mut old, "IsRespawning").is_some_and(|r| r != 0.0) {
        old.put_string("respawn_stage", "start".to_string());
    }
    old
}

/// Scheduled function events.
pub(super) fn scheduled_events(old: Vec<NbtTag>) -> NbtCompound {
    let events = old
        .into_iter()
        .filter_map(|t| {
            let NbtTag::Compound(mut event) = t else {
                return None;
            };
            let mut new = NbtCompound::new();
            new.put_string("id", take_string(&mut event, "Name")?);
            if let Some(time) = take_number(&mut event, "TriggerTime") {
                new.put_long("trigger_time", time as i64);
            }
            if let Some(mut callback) = take_compound(&mut event, "Callback") {
                rename(&mut callback, "Name", "id");
                rename(&mut callback, "Type", "type");
                new.put_compound("callback", callback);
            }
            Some(NbtTag::Compound(new))
        })
        .collect();
    let mut data = NbtCompound::new();
    data.put_list("events", events);
    data
}
