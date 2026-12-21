use pumpkin_command::node::attached::AttachedNode;
use pumpkin_command::node::attached::NodeId;
use pumpkin_command::node::tree::Tree;
use pumpkin_config::CommandsConfig;
use pumpkin_core::command::commands::default_dispatcher;
use pumpkin_core::command::context::command_source::CommandSource;
use pumpkin_util::permission::PermissionManager;
use std::io::Write;

fn name(tree: &Tree<CommandSource>, id: NodeId) -> String {
    let n = &tree[id];
    let s = n.name();
    if matches!(n, AttachedNode::Argument(_)) {
        format!("<{s}>")
    } else {
        s
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    let manager = PermissionManager::new();
    let dispatcher = default_dispatcher(&manager, &CommandsConfig::default());
    let tree = &dispatcher.tree;
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let path = &line[5..];
        let mut cur: Option<NodeId> = Some(pumpkin_command::node::tree::ROOT_NODE_ID);
        if path != "/" {
            for part in path[1..].split('/') {
                cur = cur.and_then(|n| {
                    tree.get_children(n)
                        .into_iter()
                        .find(|c| name(tree, *c) == part)
                });
            }
        }
        let Some(id) = cur else {
            writeln!(out, "<missing>").unwrap();
            continue;
        };
        let node = &tree[id];
        let kind = match node {
            AttachedNode::Root(_) => "root",
            AttachedNode::Argument(_) => "arg",
            _ => "lit",
        };
        let mut kids: Vec<String> = tree
            .get_children(id)
            .into_iter()
            .map(|c| name(tree, c))
            .collect();
        kids.sort();
        let redirect = node.redirect().is_some();
        writeln!(
            out,
            "{kind}|{}|{}|{}",
            u8::from(node.command().is_some()),
            u8::from(redirect),
            kids.join(",")
        )
        .unwrap();
    }
}
