//! Conversions between the plugin interface's enums and the server's own tables, by name.
//!
//! The two sides are generated at different times, so their order and length can differ. A
//! value one side has no name for is reported instead of being mapped to a neighbour.

use std::{collections::HashMap, fmt::Debug};

/// A name reduced to its letters and digits in lower case, so `FrostBite`, `frost_bite`,
/// `frost-bite` and `minecraft:frost_bite` all compare equal.
#[must_use]
pub fn canonical_name(name: &str) -> String {
    let name = name.rsplit(':').next().unwrap_or(name);
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The `snake_case` form of an enum case printed with `{:?}`, such as `Kind::HappyVillager`.
#[must_use]
pub fn snake_name(debug: &str) -> String {
    let case = debug.rsplit(':').next().unwrap_or(debug);
    let mut name = String::with_capacity(case.len() + 4);
    for c in case.chars() {
        if c.is_ascii_uppercase() && !name.is_empty() {
            name.push('_');
        }
        name.push(c.to_ascii_lowercase());
    }
    name
}

/// The number of cases of `enum <enum_name>` in the WIT source `wit`.
#[must_use]
pub fn wit_enum_case_count(wit: &str, enum_name: &str) -> Option<usize> {
    let header = format!("enum {enum_name} {{");
    let body = &wit[wit.find(&header)? + header.len()..];
    let body = &body[..body.find('}')?];
    Some(
        body.lines()
            .map(|line| line.split("//").next().unwrap_or_default())
            .flat_map(|line| line.split(','))
            .filter(|case| !case.trim().is_empty())
            .count(),
    )
}

/// Name-based mapping between a plugin interface enum `W` and server values `I`.
pub struct WitEnumMap<W, I> {
    to_wit: HashMap<String, W>,
    from_wit: Vec<Option<I>>,
    /// The interface cases in `snake_case`, by discriminant.
    case_names: Vec<String>,
}

impl<W: Copy + Debug, I: Clone> WitEnumMap<W, I> {
    /// Builds the mapping from every case of `W` and the server's values with their names.
    ///
    /// # Safety
    /// `W` must be a field-less one-byte enum whose discriminants are exactly
    /// `0..wit_case_count`, which is how the component bindings lay out a WIT `enum` of at
    /// most 256 cases. Pass the case count of the WIT definition `W` was generated from.
    #[must_use]
    pub unsafe fn new<'a>(
        wit_case_count: usize,
        internal: impl IntoIterator<Item = (&'a str, I)>,
    ) -> Self {
        let internal: HashMap<String, I> = internal
            .into_iter()
            .map(|(name, value)| (canonical_name(name), value))
            .collect();
        // SAFETY: the caller upholds the same contract.
        unsafe {
            Self::with_lookup(wit_case_count, |snake_name| {
                let name = canonical_name(snake_name);
                internal.get(&name).map(|value| (name, value.clone()))
            })
        }
    }

    /// Like [`Self::new`], for server values that can only be looked up by name. `lookup` gets
    /// each interface case as a `snake_case` name and returns the server value with the key
    /// [`Self::to_wit`] will be asked for.
    ///
    /// # Safety
    /// The same contract as [`Self::new`].
    #[must_use]
    pub unsafe fn with_lookup(
        wit_case_count: usize,
        lookup: impl Fn(&str) -> Option<(String, I)>,
    ) -> Self {
        assert_eq!(
            size_of::<W>(),
            1,
            "a WIT enum of at most 256 cases is one byte"
        );
        assert!(wit_case_count <= 256);
        let mut to_wit = HashMap::with_capacity(wit_case_count);
        let mut from_wit = Vec::with_capacity(wit_case_count);
        let mut case_names = Vec::with_capacity(wit_case_count);
        for discriminant in 0..wit_case_count {
            let discriminant = discriminant as u8;
            // SAFETY: the caller guarantees every value below `wit_case_count` is a case of `W`.
            let case = unsafe { std::mem::transmute_copy::<u8, W>(&discriminant) };
            let case_name = snake_name(&format!("{case:?}"));
            match lookup(&case_name) {
                Some((key, value)) => {
                    to_wit.insert(canonical_name(&key), case);
                    from_wit.push(Some(value));
                }
                None => from_wit.push(None),
            }
            case_names.push(case_name);
        }
        Self {
            to_wit,
            from_wit,
            case_names,
        }
    }

    /// The interface case named like the server value `internal_name`.
    #[must_use]
    pub fn to_wit(&self, internal_name: &str) -> Option<W> {
        self.to_wit.get(&canonical_name(internal_name)).copied()
    }

    /// The server value named like the interface case with discriminant `discriminant`.
    #[must_use]
    pub fn from_wit(&self, discriminant: u8) -> Option<I> {
        self.from_wit.get(usize::from(discriminant))?.clone()
    }

    /// The interface cases the server has no value for, in `snake_case`.
    #[must_use]
    pub fn cases_without_value(&self) -> Vec<&str> {
        self.case_names
            .iter()
            .zip(&self.from_wit)
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// Like [`Self::to_wit`], with an error naming the value the interface cannot express.
    pub fn try_to_wit(&self, kind: &str, internal_name: &str) -> wasmtime::Result<W> {
        self.to_wit(internal_name).ok_or_else(|| {
            wasmtime::Error::msg(format!(
                "this plugin API version has no {kind} named {internal_name}"
            ))
        })
    }

    /// Like [`Self::from_wit`], with an error naming the case the server does not have.
    pub fn try_from_wit(&self, kind: &str, case: W) -> wasmtime::Result<I> {
        // SAFETY: `new` checked that `W` is one byte, and every enum value is a valid `u8`.
        let discriminant = unsafe { std::mem::transmute_copy::<W, u8>(&case) };
        self.from_wit(discriminant)
            .ok_or_else(|| wasmtime::Error::msg(format!("the server has no {kind} {case:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::{WitEnumMap, canonical_name, snake_name, wit_enum_case_count};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u8)]
    #[allow(dead_code)]
    enum Fruit {
        Apple,
        BloodOrange,
        Cherry,
    }

    #[test]
    fn names_compare_without_case_and_separators() {
        for name in [
            "FrostBite",
            "frost_bite",
            "frost-bite",
            "minecraft:frost_bite",
        ] {
            assert_eq!(canonical_name(name), "frostbite");
        }
    }

    #[test]
    fn enum_cases_are_named_in_snake_case() {
        assert_eq!(snake_name("Fruit::BloodOrange"), "blood_orange");
        assert_eq!(snake_name("Apple"), "apple");
    }

    #[test]
    fn values_found_by_name_map_back_by_their_key() {
        let lookup = |name: &str| match name {
            "apple" => Some(("7".to_string(), 7u8)),
            "blood_orange" => Some(("9".to_string(), 9u8)),
            _ => None,
        };
        // SAFETY: `Fruit` is a one-byte enum with the three cases 0, 1 and 2.
        let map = unsafe { WitEnumMap::<Fruit, u8>::with_lookup(3, lookup) };
        assert_eq!(map.to_wit("9"), Some(Fruit::BloodOrange));
        assert_eq!(map.to_wit("8"), None);
        assert_eq!(map.from_wit(Fruit::Apple as u8), Some(7));
        assert_eq!(map.from_wit(Fruit::Cherry as u8), None);
    }

    #[test]
    fn cases_of_a_wit_enum_are_counted() {
        let wit = "interface x {\n  enum other { a }\n  enum fruit {\n    apple, // red\n    blood-orange,\n\n    cherry\n  }\n}";
        assert_eq!(wit_enum_case_count(wit, "fruit"), Some(3));
        assert_eq!(wit_enum_case_count(wit, "other"), Some(1));
        assert_eq!(wit_enum_case_count(wit, "missing"), None);
    }

    #[test]
    fn values_map_by_name_when_the_two_sides_differ() {
        // The server knows a value the interface lacks, sorted in the middle, and lacks one
        // the interface has.
        let internal = [("apple", 10), ("banana", 20), ("blood_orange", 30)];
        // SAFETY: `Fruit` is a one-byte enum with the three cases 0, 1 and 2.
        let map = unsafe { WitEnumMap::<Fruit, i32>::new(3, internal) };

        assert_eq!(
            map.to_wit("minecraft:blood_orange"),
            Some(Fruit::BloodOrange)
        );
        assert_eq!(map.to_wit("banana"), None);
        assert!(map.try_to_wit("fruit", "banana").is_err());

        assert_eq!(map.from_wit(Fruit::BloodOrange as u8), Some(30));
        assert_eq!(map.from_wit(Fruit::Cherry as u8), None);
        assert_eq!(map.cases_without_value(), ["cherry"]);
        assert_eq!(map.from_wit(3), None);
        assert!(map.try_from_wit("fruit", Fruit::Cherry).is_err());
        assert_eq!(map.try_from_wit("fruit", Fruit::Apple).unwrap(), 10);
    }
}
