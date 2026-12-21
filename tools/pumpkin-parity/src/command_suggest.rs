use pumpkin_core::command::CommandSender;
use std::io::Write;

/// Same output contract as CommandSuggestOracle: `start-end|count|digest|first 12 texts` (TAB separated).
/// The digest is FNV-1a 64 over all texts joined by newline.
fn digest(texts: &[String]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in texts.join("\n").bytes() {
        h ^= u64::from(byte);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

pub fn run(corpus: &str, out: &mut impl Write) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let root = std::env::temp_dir().join(format!("pumpkin-suggest-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    rt.block_on(async {
        let server = crate::worldgen::boot(&root).await;
        let source = CommandSender::Console.into_source(&server);
        let dispatcher = server.command_dispatcher.load();
        for line in corpus.lines() {
            let s = dispatcher.suggest_with_range(line, &source);
            let texts: Vec<String> = s
                .suggestions
                .iter()
                .map(|x| {
                    x.text
                        .cached_text()
                        .to_string()
                        .replace('\t', "\\t")
                        .replace('\n', "\\n")
                })
                .collect();
            let head = texts
                .iter()
                .take(if std::env::var("CS_FULL").is_ok() {
                    usize::MAX
                } else {
                    12
                })
                .cloned()
                .collect::<Vec<_>>()
                .join("\t");
            let (start, end) = if texts.is_empty() {
                (0, 0)
            } else {
                (s.range.start, s.range.end)
            };
            writeln!(
                out,
                "{start}-{end}|{}|{}|{head}",
                texts.len(),
                digest(&texts)
            )
            .unwrap();
        }
    });
    let _ = std::fs::remove_dir_all(&root);
}
