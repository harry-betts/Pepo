use pumpkin_command::errors::error_types::TemplateText;
use pumpkin_command::node::attached::AttachedNode;
use pumpkin_core::command::CommandSender;
use std::io::Write;

fn key(e: &pumpkin_command::errors::command_syntax_error::CommandSyntaxError) -> String {
    match e.error_type.text() {
        TemplateText::TranslationKey(java, _) => java.to_string(),
        TemplateText::Literal(s) => format!("lit:{s}"),
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let root = std::env::temp_dir().join(format!("pumpkin-parse-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    rt.block_on(async {
        let server = crate::worldgen::boot(&root).await;
        let source = CommandSender::Console.into_source(&server);
        let dispatcher = server.command_dispatcher.load();
        for line in corpus.lines() {
            if line.is_empty() {
                writeln!(out, "<empty>").unwrap();
                continue;
            }
            let res = dispatcher.parse_input(line, &source);
            let tree = &dispatcher.tree;
            let mut nodes: Vec<String> = Vec::new();
            let mut cur = Some(&res.context);
            while let Some(c) = cur {
                for pn in &c.nodes {
                    let n = &tree[pn.node];
                    let nm = n.name();
                    nodes.push(if matches!(n, AttachedNode::Argument(_)) {
                        format!("<{nm}>")
                    } else {
                        nm
                    });
                }
                cur = c.child.as_deref();
            }
            let mut errs: Vec<String> = res
                .errors
                .iter()
                .map(|(id, e)| {
                    let n = &tree[*id];
                    let nm = n.name();
                    let nm = if matches!(n, AttachedNode::Argument(_)) {
                        format!("<{nm}>")
                    } else {
                        nm
                    };
                    let cursor = e.context.as_ref().map_or(-1, |c| c.cursor as i64);
                    format!("{nm}@{cursor}:{}", key(e))
                })
                .collect();
            errs.sort();
            let remaining = line.chars().count().saturating_sub(res.reader.cursor());
            writeln!(out, "{}|{}|{}", nodes.join("/"), remaining, errs.join(";")).unwrap();
        }
    });
    let _ = std::fs::remove_dir_all(&root);
}
