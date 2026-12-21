//! Vanilla `ServerRecipeBook` state: the recipes a player knows, the ones still to be highlighted and the
//! four GUI settings. Only recipe ids are kept (no per-tick work, a few strings per unlocked recipe).

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use rustc_hash::FxHashSet;

/// NBT field names of `RecipeBookSettings.Packed`: (gui open, filtering craftable) per book type.
const SETTING_NAMES: [(&str, &str); 4] = [
    ("isGuiOpen", "isFilteringCraftable"),
    ("isFurnaceGuiOpen", "isFurnaceFilteringCraftable"),
    (
        "isBlastingFurnaceGuiOpen",
        "isBlastingFurnaceFilteringCraftable",
    ),
    ("isSmokerGuiOpen", "isSmokerFilteringCraftable"),
];

#[derive(Default)]
pub struct RecipeBook {
    known: Vec<String>,
    known_set: FxHashSet<String>,
    highlight: Vec<String>,
    /// `[open, filtering]` per book type (crafting, furnace, blast furnace, smoker).
    settings: [[bool; 2]; 4],
}

fn normalize(id: &str) -> String {
    if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    }
}

impl RecipeBook {
    /// Vanilla `ServerRecipeBook.add` + `addHighlight`. True if the recipe was new.
    pub fn add(&mut self, id: &str) -> bool {
        let id = normalize(id);
        if self.known_set.contains(&id) {
            return false;
        }
        self.known_set.insert(id.clone());
        self.known.push(id.clone());
        self.highlight.push(id);
        true
    }

    /// Vanilla `ServerRecipeBook.remove`. True if the recipe was known.
    pub fn remove(&mut self, id: &str) -> bool {
        let id = normalize(id);
        if !self.known_set.remove(&id) {
            return false;
        }
        self.known.retain(|known| *known != id);
        self.highlight.retain(|highlighted| *highlighted != id);
        true
    }

    /// The known recipe ids in unlock order.
    #[must_use]
    pub fn known_ids(&self) -> &[String] {
        &self.known
    }

    /// Number of known recipes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.known.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    pub fn clear(&mut self) {
        self.known.clear();
        self.known_set.clear();
        self.highlight.clear();
    }

    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.known_set.contains(&normalize(id))
    }

    /// Vanilla `removeHighlight`, sent by the client when a recipe was seen.
    pub fn remove_highlight(&mut self, id: &str) {
        let id = normalize(id);
        self.highlight.retain(|highlighted| *highlighted != id);
    }

    /// The known ids and the ids still to be highlighted, for the packet that lists the whole book.
    #[must_use]
    pub fn join_sets(&self) -> (FxHashSet<String>, FxHashSet<String>) {
        (
            self.known_set.clone(),
            self.highlight.iter().cloned().collect(),
        )
    }

    /// `[open, filtering]` per book type (crafting, furnace, blast furnace, smoker), for `CRecipeBookSettings`.
    #[must_use]
    pub const fn settings(&self) -> [[bool; 2]; 4] {
        self.settings
    }

    pub fn set_setting(&mut self, book_type: i32, open: bool, filtering: bool) {
        if let Some(slot) = usize::try_from(book_type)
            .ok()
            .and_then(|index| self.settings.get_mut(index))
        {
            *slot = [open, filtering];
        }
    }

    pub fn read_nbt(&mut self, nbt: &NbtCompound) {
        self.clear();
        let Some(book) = nbt.get_compound("recipeBook") else {
            return;
        };
        if let Some(list) = book.get_list("recipes") {
            for tag in list {
                if let NbtTag::String(id) = tag {
                    self.add(id);
                }
            }
        }
        self.highlight.clear();
        if let Some(list) = book.get_list("toBeDisplayed") {
            for tag in list {
                if let NbtTag::String(id) = tag {
                    self.highlight.push(normalize(id));
                }
            }
        }
        for (slot, (open, filtering)) in self.settings.iter_mut().zip(SETTING_NAMES) {
            *slot = [
                book.get_bool(open).unwrap_or(false),
                book.get_bool(filtering).unwrap_or(false),
            ];
        }
    }

    pub fn write_nbt(&self, nbt: &mut NbtCompound) {
        let mut book = NbtCompound::new();
        for (slot, (open, filtering)) in self.settings.iter().zip(SETTING_NAMES) {
            if slot[0] {
                book.put_bool(open, true);
            }
            if slot[1] {
                book.put_bool(filtering, true);
            }
        }
        book.put_list(
            "recipes",
            self.known
                .iter()
                .map(|id| NbtTag::String(id.as_str().into()))
                .collect(),
        );
        book.put_list(
            "toBeDisplayed",
            self.highlight
                .iter()
                .map(|id| NbtTag::String(id.as_str().into()))
                .collect(),
        );
        nbt.put_compound("recipeBook", book);
    }
}

/// The filter of `CRecipeBookAdd::filtered`: a recipe is listed when `known` has it, highlighted when `highlight` has it.
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
pub fn recipe_filter<'a>(
    known: &'a FxHashSet<String>,
    highlight: &'a FxHashSet<String>,
) -> impl Fn(&str) -> Option<bool> + Sync + 'a {
    move |id| {
        let id = normalize(id);
        known.contains(&id).then(|| highlight.contains(&id))
    }
}
