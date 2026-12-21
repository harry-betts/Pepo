//! Memory probe: force-load growing square radii of chunks and report resident memory after each step.
//! corpus lines: `radius <r>`; output: `radius loaded_chunks rss_kb`.
use pumpkin_data::dimension::Dimension;
use std::io::Write;

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find(|l| l.starts_with("VmRSS:")).map(|l| {
                l.split_whitespace()
                    .nth(1)
                    .unwrap_or("0")
                    .parse()
                    .unwrap_or(0)
            })
        })
        .unwrap_or(0)
}

pub fn run(corpus: &str, out: &mut impl Write) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let root = std::env::temp_dir().join(format!("pumpkin-mem-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    rt.block_on(async {
        let server = crate::worldgen::boot(&root).await;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let source = pumpkin_core::command::CommandSender::Console.into_source(&server);
        let dispatcher = server.command_dispatcher.load();
        writeln!(out, "baseline 0 {}", rss_kb()).unwrap();
        let mut prev = 0i32;
        for line in corpus.lines().filter(|l| l.starts_with("radius ")) {
            let r: i32 = line[7..].trim().parse().unwrap();
            // force-load the new ring in 16x16 chunk blocks (vanilla allows 256 chunks per command)
            for cx in (-r..=r).step_by(16) {
                for cz in (-r..=r).step_by(16) {
                    if cx.abs() <= prev && cz.abs() <= prev && prev > 0 {
                        continue;
                    }
                    let (x2, z2) = ((cx + 15).min(r), (cz + 15).min(r));
                    let cmd = format!(
                        "forceload add {} {} {} {}",
                        cx * 16,
                        cz * 16,
                        x2 * 16 + 15,
                        z2 * 16 + 15
                    );
                    let _ = dispatcher.execute_input(&cmd, &source);
                }
            }
            prev = r;
            let want = ((2 * r + 1) * (2 * r + 1)) as usize;
            let mut ticks = 0;
            while world.level.loaded_chunks.len() < want && ticks < 6000 {
                let s = server.clone();
                tokio::task::block_in_place(|| s.tick());
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                ticks += 1;
            }
            for _ in 0..40 {
                let s = server.clone();
                tokio::task::block_in_place(|| s.tick());
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            writeln!(
                out,
                "{} {} {}",
                r,
                world.level.loaded_chunks.len(),
                rss_kb()
            )
            .unwrap();
            out.flush().unwrap();
        }
    });
    let _ = std::fs::remove_dir_all(&root);
}
