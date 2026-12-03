use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub fn load_functions_from_dir<S: std::hash::BuildHasher>(
    namespace: &str,
    function_dir: &Path,
    functions: &mut HashMap<String, Vec<String>, S>,
) {
    if !function_dir.is_dir() {
        return;
    }
    load_functions_recursive(namespace, function_dir, function_dir, functions);
}

fn load_functions_recursive<S: std::hash::BuildHasher>(
    namespace: &str,
    base_dir: &Path,
    current_dir: &Path,
    functions: &mut HashMap<String, Vec<String>, S>,
) {
    let Ok(entries) = crate::data::datapack::pack_view::read_dir(current_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            load_functions_recursive(namespace, base_dir, &path, functions);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mcfunction"))
            && let Ok(rel_path) = path.strip_prefix(base_dir)
        {
            let mut stem_path = rel_path.to_string_lossy().to_string();
            if let Some(s) = stem_path.strip_suffix(".mcfunction") {
                stem_path = s.to_string();
            }
            // Convert Windows backslashes to forward slashes if any
            let stem_path = stem_path.replace('\\', "/");
            let function_id = format!("{namespace}:{stem_path}");
            if let Ok(content) = fs::read_to_string(&path) {
                functions.insert(function_id, join_function_lines(&content));
            }
        }
    }
}

/// Splits a function file into commands: blank lines and `#` comments are skipped and a line ending in `\` continues
/// on the next line (whose leading whitespace is dropped), like vanilla's `CommandFunction.fromLines`.
fn join_function_lines(content: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let mut pending: Option<String> = None;
    for raw in content.lines() {
        let line = raw.trim_end();
        let joined = match pending.take() {
            Some(mut previous) => {
                previous.push_str(line.trim_start());
                previous
            }
            None => {
                let line = line.trim_start();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                line.to_owned()
            }
        };
        if let Some(stripped) = joined.strip_suffix('\\') {
            pending = Some(stripped.to_owned());
        } else {
            commands.push(joined.strip_prefix('/').unwrap_or(&joined).to_owned());
        }
    }
    if let Some(rest) = pending {
        commands.push(rest);
    }
    commands
}

pub fn load_function_tags_from_dir<S: std::hash::BuildHasher>(
    namespace: &str,
    tags_dir: &Path,
    function_tags: &mut HashMap<String, Vec<String>, S>,
) {
    let function_tags_dir = tags_dir.join("function");
    let function_tags_dir_plural = tags_dir.join("functions");
    for dir in [&function_tags_dir, &function_tags_dir_plural] {
        if dir.is_dir() {
            load_tags_recursive(namespace, dir, dir, function_tags);
        }
    }
}

fn load_tags_recursive<S: std::hash::BuildHasher>(
    namespace: &str,
    base_dir: &Path,
    current_dir: &Path,
    tags: &mut HashMap<String, Vec<String>, S>,
) {
    let Ok(entries) = crate::data::datapack::pack_view::read_dir(current_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            load_tags_recursive(namespace, base_dir, &path, tags);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            && let Ok(rel_path) = path.strip_prefix(base_dir)
        {
            let mut stem_path = rel_path.to_string_lossy().to_string();
            if let Some(s) = stem_path.strip_suffix(".json") {
                stem_path = s.to_string();
            }
            let stem_path = stem_path.replace('\\', "/");
            let tag_id = format!("{namespace}:{stem_path}");
            if let Ok(content) = fs::read_to_string(&path)
                && let Ok(val) = serde_json::from_str::<serde_json::Value>(&content)
                && let Some(values_arr) = val.get("values").and_then(serde_json::Value::as_array)
            {
                // Entries are `"id"` or `{"id": ..., "required": ...}`.
                let list: Vec<String> = values_arr
                    .iter()
                    .filter_map(|v| {
                        v.as_str()
                            .or_else(|| v.get("id").and_then(serde_json::Value::as_str))
                            .map(ToString::to_string)
                    })
                    .collect();
                let entry = tags.entry(tag_id).or_default();
                if val.get("replace").and_then(serde_json::Value::as_bool) == Some(true) {
                    entry.clear();
                }
                entry.extend(list);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{join_function_lines, load_function_tags_from_dir};

    #[test]
    fn function_tag_replace_drops_lower_pack_values() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut tags = std::collections::HashMap::new();
        for (pack, json) in [
            ("low", r#"{"values": ["a:one"]}"#),
            ("high", r#"{"replace": true, "values": [{"id": "a:two"}]}"#),
        ] {
            let dir = temp.path().join(pack).join("tags");
            std::fs::create_dir_all(dir.join("function")).expect("dirs");
            std::fs::write(dir.join("function/load.json"), json).expect("write");
            load_function_tags_from_dir("minecraft", &dir, &mut tags);
        }
        assert_eq!(tags["minecraft:load"], ["a:two".to_string()]);
    }

    #[test]
    fn parse_mcfunction_content() {
        let content = "# This is a comment\nsay Hello world\n/give @p diamond 1\n\n# Another comment\ngive @p stick 5\n";
        let lines = join_function_lines(content);

        assert_eq!(
            lines,
            vec![
                "say Hello world".to_string(),
                "give @p diamond 1".to_string(),
                "give @p stick 5".to_string()
            ]
        );
    }

    #[test]
    fn backslash_continues_a_command_on_the_next_line() {
        // vanilla: the next line's leading whitespace is dropped, the text before the backslash is kept
        let lines = join_function_lines("setblock ~ ~ ~ \\\n   gold_block\nsay hi\n");
        assert_eq!(
            lines,
            vec![
                "setblock ~ ~ ~ gold_block".to_string(),
                "say hi".to_string()
            ]
        );
    }
}
