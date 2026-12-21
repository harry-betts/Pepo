//! Probe for `RandomSequencesOracle`: the same op language over `pumpkin_core::world::random_sequences`.
use pumpkin_core::world::random_sequences::RandomSequences;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::random::RandomImpl;
use std::io::Write;

fn canon(tag: &NbtTag) -> String {
    match tag {
        NbtTag::Compound(c) => {
            let mut keys: Vec<_> = c.child_tags.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|k| format!("{k}:{}", canon(&c.child_tags[*k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        NbtTag::LongArray(v) => format!(
            "[L;{}]",
            v.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
        ),
        NbtTag::Byte(b) => format!("{b}b"),
        NbtTag::Int(i) => i.to_string(),
        NbtTag::Long(l) => format!("{l}L"),
        NbtTag::String(s) => format!("\"{s}\""),
        other => format!("{other:?}"),
    }
}

fn bool01(s: &str) -> bool {
    s == "1"
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let p: Vec<&str> = line.split(' ').collect();
        let ws: i64 = p[0].parse().expect("world seed");
        let mut seqs = RandomSequences::new();
        let mut res: Vec<String> = Vec::new();
        for op in &p[1..] {
            let r = if let Some(rest) = op.strip_prefix("draw:") {
                let (id, kind) = rest.rsplit_once(':').expect("kind");
                let rs = seqs.get(id, ws);
                match kind.as_bytes()[0] {
                    b'l' => rs.next_i64().to_string(),
                    b'i' => rs.next_i32().to_string(),
                    b'z' => rs.next_bool().to_string(),
                    b'f' => format!("{:x}", rs.next_f32().to_bits()),
                    b'd' => format!("{:x}", rs.next_f64().to_bits()),
                    b'g' => format!("{:x}", rs.next_gaussian().to_bits()),
                    b'b' => rs
                        .next_bounded_i32(kind[1..].parse().expect("bound"))
                        .to_string(),
                    b'r' => {
                        let (a, b) = kind[1..].split_once('_').expect("range");
                        let (a, b): (i32, i32) = (a.parse().expect("min"), b.parse().expect("max"));
                        (rs.next_bounded_i32(b.wrapping_sub(a).wrapping_add(1))
                            .wrapping_add(a))
                        .to_string()
                    }
                    _ => panic!("kind {kind}"),
                }
            } else if let Some(id) = op.strip_prefix("reset:") {
                seqs.reset(id, ws);
                "r".into()
            } else if let Some(rest) = op.strip_prefix("reseto:") {
                let q: Vec<&str> = rest.rsplitn(4, ':').collect();
                // rsplitn: [sid, ws, salt, id]
                seqs.reset_with_options(
                    q[3],
                    ws,
                    q[2].parse().expect("salt"),
                    bool01(q[1]),
                    bool01(q[0]),
                );
                "r".into()
            } else if *op == "clear" {
                seqs.clear().to_string()
            } else if let Some(rest) = op.strip_prefix("defaults:") {
                let q: Vec<&str> = rest.split(':').collect();
                seqs.set_seed_defaults(q[0].parse().expect("salt"), bool01(q[1]), bool01(q[2]));
                "d".into()
            } else if *op == "keys" {
                let mut keys = seqs.get_sequence_keys();
                keys.sort();
                format!("[{}]", keys.join(","))
            } else if *op == "save" {
                canon(&NbtTag::Compound(seqs.to_nbt()))
            } else if *op == "load" {
                seqs = RandomSequences::from_nbt(&seqs.to_nbt()).expect("round trip");
                "l".into()
            } else if let Some(rest) = op.strip_prefix("decode:") {
                let q: Vec<&str> = rest.splitn(4, ':').collect();
                let mut data = NbtCompound::new();
                data.put_int("salt", q[0].parse().expect("salt"));
                if q[1] != "_" {
                    data.put_bool("include_world_seed", bool01(q[1]));
                }
                if q[2] != "_" {
                    data.put_bool("include_sequence_id", bool01(q[2]));
                }
                let mut sequences = NbtCompound::new();
                for entry in q[3].split(';').filter(|e| !e.is_empty()) {
                    let (id, state) = entry.split_once('=').expect("entry");
                    let (lo, hi) = state.split_once(',').expect("state");
                    let mut e = NbtCompound::new();
                    e.put(
                        "source",
                        NbtTag::LongArray(vec![lo.parse().expect("lo"), hi.parse().expect("hi")]),
                    );
                    sequences.put_compound(id, e);
                }
                data.put_compound("sequences", sequences);
                match RandomSequences::from_nbt(&data) {
                    Some(decoded) => {
                        seqs = decoded;
                        "ok".into()
                    }
                    None => "err".into(),
                }
            } else {
                panic!("op {op}");
            };
            res.push(r);
        }
        writeln!(out, "{line}|{}", res.join(" ")).expect("write");
    }
}
