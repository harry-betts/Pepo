use std::io::Write;

use crate::packet_readers;

/// Corpus lines: "<dir> <state> <id> <name> <hex incl. varint id>" (vanilla-generated samples).
/// Prints "ok" when the Pumpkin ServerPacket reader for (state, id) consumes the payload exactly,
/// "TRAILING<n>" when bytes are left, "ERR <e>" on a read error, "NOREADER" when no struct exists.
pub fn run(corpus: &str, out: &mut impl Write) {
    let table = packet_readers::table();
    for line in corpus.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let p: Vec<&str> = line.split(' ').collect();
        let (dir, state, id, hex) = (p[0], p[1], p[2].parse::<i32>().unwrap(), p[4]);
        if dir != "serverbound" || hex == "NONE" {
            writeln!(out, "skip").unwrap();
            continue;
        }
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        // skip the varint packet id
        let mut n = 0;
        while bytes[n] & 0x80 != 0 {
            n += 1;
        }
        let payload = &bytes[n + 1..];
        match table.iter().find(|(s, i, _, _)| *s == state && *i == id) {
            None => writeln!(out, "NOREADER").unwrap(),
            Some((_, _, _, f)) => match f(payload) {
                Ok(0) => writeln!(out, "ok").unwrap(),
                Ok(k) => writeln!(out, "TRAILING{k}").unwrap(),
                Err(e) => writeln!(out, "ERR {e}").unwrap(),
            },
        }
    }
}
