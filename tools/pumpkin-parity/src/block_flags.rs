use pumpkin_data::{BlockDirection, BlockState, BlockStateId};
use std::io::Write;

/// Mirrors BlockFlagsOracle: "<id> <solid><air><replaceable> <down><up><north><south><west><east>" or "<id> -".
pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let id: u16 = line.parse().expect("state id");
        let Some(sid) = BlockStateId::new(id) else {
            writeln!(out, "{id} -").unwrap();
            continue;
        };
        let state: &BlockState = sid.to_state();
        let dirs = [
            BlockDirection::Down,
            BlockDirection::Up,
            BlockDirection::North,
            BlockDirection::South,
            BlockDirection::West,
            BlockDirection::East,
        ];
        let sturdy: String = dirs
            .iter()
            .map(|d| if state.is_side_solid(*d) { '1' } else { '0' })
            .collect();
        writeln!(
            out,
            "{id} {}{}{} {sturdy}",
            u8::from(state.is_solid()),
            u8::from(state.is_air()),
            u8::from(state.replaceable())
        )
        .unwrap();
    }
}
