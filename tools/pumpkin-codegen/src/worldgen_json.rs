//! The vanilla documents a data pack's noise settings may refer to, embedded minified for the run time parser.
use proc_macro2::TokenStream;
use quote::quote;
use std::{fs, path::Path};

const REGISTRIES: [&str; 6] = [
    "block_state_provider",
    "density_function",
    "material_condition",
    "material_rule",
    "noise",
    "noise_settings",
];

fn collect(base: &Path, dir: &Path, registry: &str, out: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("Failed to read {}: {err}", dir.display()))
        .flatten()
    {
        let path = entry.path();
        if path.is_dir() {
            collect(base, &path, registry, out);
        } else if path.extension().is_some_and(|ext| ext == "json") {
            let id = path
                .strip_prefix(base)
                .unwrap()
                .with_extension("")
                .to_string_lossy()
                .into_owned();
            let mut value: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&path).expect("readable worldgen file"))
                    .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            if let Some(object) = value.as_object_mut() {
                // only used by vanilla's debug screen
                object.shift_remove("debug_functions");
            }
            out.push((format!("{registry}/{id}"), value.to_string()));
        }
    }
}

pub fn build() -> TokenStream {
    let worldgen = Path::new("../../assets/datapack/data/minecraft/worldgen");
    let mut documents = Vec::new();
    for registry in REGISTRIES {
        let dir = worldgen.join(registry);
        collect(&dir, &dir, registry, &mut documents);
    }
    documents.sort();
    let entries = documents.iter().map(|(key, json)| quote! { (#key, #json) });
    quote! {
        /// `(registry/path, JSON)` of vanilla's worldgen documents, sorted by key.
        pub static DOCUMENTS: &[(&str, &str)] = &[#(#entries),*];

        /// The `minecraft:` document `path` of `registry`.
        #[must_use]
        pub fn get(registry: &str, path: &str) -> Option<&'static str> {
            DOCUMENTS
                .binary_search_by(|(key, _)| {
                    key.split_once('/').unwrap_or((key, "")).cmp(&(registry, path))
                })
                .ok()
                .map(|index| DOCUMENTS[index].1)
        }
    }
}
