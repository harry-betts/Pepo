use crate::context::string_range::StringRange;
use crate::suggestion::{Suggestion, SuggestionText};
use pumpkin_util::text::TextComponent;
use std::borrow::Borrow;
use std::cmp::Ordering;

/// Represents a builder of [`Suggestion`]s.
pub struct SuggestionsBuilder {
    /// Represents the starting position of the [`SuggestionsBuilder`]
    /// from the start of the input string.
    pub start: usize,

    /// Represents the input of the [`SuggestionsBuilder`].
    pub input: String,

    /// Represents the lowercase version of the input of the [`SuggestionsBuilder`].
    pub input_lowercase: String,

    /// The eventual result of this [`SuggestionsBuilder`].
    pub result: Vec<Suggestion>,

    /// A value of `start` together with the offset in `input_lowercase` that
    /// it corresponds to. Lowercasing can change how many bytes a character
    /// takes, so the two offsets differ after such a character.
    lowercase_start: (usize, usize),
}

impl SuggestionsBuilder {
    /// Constructs a new [`SuggestionsBuilder`] from the given
    /// input string and a starting position relative to it.
    #[must_use]
    pub fn new(input: &str, start: usize) -> Self {
        Self {
            input: input.to_string(),
            input_lowercase: input.to_lowercase(),
            start,
            result: Vec::new(),
            lowercase_start: (start, Self::lowercase_offset(input, start)),
        }
    }

    /// The starting position, moved back to the start of the character it
    /// points into and never past the end of the input.
    fn bounded_start(&self) -> usize {
        self.input.floor_char_boundary(self.start)
    }

    /// The offset in the lowercase copy of `input` that the byte offset
    /// `start` in `input` corresponds to.
    fn lowercase_offset(input: &str, start: usize) -> usize {
        let prefix = &input[..input.floor_char_boundary(start)];
        if prefix.is_ascii() {
            return prefix.len();
        }
        // `str::to_lowercase` maps one character at a time. The only
        // context-dependent case is the final sigma, and both of its forms
        // have the same length.
        prefix
            .chars()
            .map(|c| c.to_lowercase().map(char::len_utf8).sum::<usize>())
            .sum()
    }

    /// Gets the remaining substring of the underlying input string.
    #[must_use]
    pub fn remaining(&self) -> &str {
        &self.input[self.bounded_start()..]
    }

    /// Gets the remaining substring of the underlying lowercased input string.
    #[must_use]
    pub fn remaining_lowercase(&self) -> &str {
        // `start` is a public field, so the stored offset is only used while
        // it still belongs to the current value.
        let offset = if self.lowercase_start.0 == self.start {
            self.lowercase_start.1
        } else {
            Self::lowercase_offset(&self.input, self.start)
        };
        self.input_lowercase.get(offset..).unwrap_or_default()
    }

    /// Builds the [`Suggestions`] object, consuming itself in the process.
    #[must_use]
    pub fn build(self) -> Suggestions {
        Suggestions::create(&self.input, self.result)
    }

    /// Adds a suggestion without a tooltip to this builder.
    #[must_use]
    pub fn suggest<T>(mut self, text: T) -> Self
    where
        T: Into<SuggestionText>,
    {
        let text = text.into();
        if text.cached_text() != self.remaining() {
            self.result.push(Suggestion::without_tooltip(
                StringRange::between(self.bounded_start(), self.input.len()),
                text,
            ));
        }
        self
    }

    /// Adds a suggestion with a tooltip to this builder.
    #[must_use]
    pub fn suggest_with_tooltip<T>(mut self, text: T, tooltip: TextComponent) -> Self
    where
        T: Into<SuggestionText>,
    {
        let text = text.into();
        if text.cached_text() != self.remaining() {
            self.result.push(Suggestion::with_tooltip(
                StringRange::between(self.bounded_start(), self.input.len()),
                text,
                tooltip,
            ));
        }
        self
    }

    /// Adds all suggestions from another [`SuggestionsBuilder`] to this one.
    #[must_use]
    pub fn append(mut self, other: Self) -> Self {
        for suggestion in other.result {
            self.result.push(suggestion);
        }
        self
    }

    /// Creates another [`SuggestionsBuilder`] from this one
    /// by copying the input and taking the starting position.
    #[must_use]
    pub fn create_offset(&self, start: usize) -> Self {
        Self {
            input: self.input.clone(),
            input_lowercase: self.input_lowercase.clone(),
            start,
            result: Vec::new(),
            lowercase_start: (start, Self::lowercase_offset(&self.input, start)),
        }
    }

    /// Takes only the values that satisfy the current builder prefix, and
    /// suggests them. For this function to work currently, **all values provided
    /// must be in lowercase**.
    ///
    /// Example:
    /// - If the builder has `b` and the values are `acacia_boat`, `blue`, and `stick`, only the first two will get counted,
    ///   as `boat` and `blue` start with the letter `b`.
    /// - If the builder has `bl` instead, only `blue` will get counted.
    #[must_use]
    pub fn filter_and_suggest_lowercase(mut self, values: Vec<String>) -> Self {
        for value in values {
            if Self::matches_substr(self.remaining_lowercase(), &value) {
                self = self.suggest(value);
            }
        }
        self
    }

    /// Takes only the values that satisfy the current builder prefix, and
    /// suggests them.
    ///
    /// Example:
    /// - If the builder has `b` and the values are `acacia_boat`, `blue`, and `stick`, only the first two will get counted,
    ///   as `boat` and `blue` start with the letter `b`.
    /// - If the builder has `bl` instead, only `blue` will get counted.
    #[must_use]
    pub fn filter_and_suggest(mut self, values: &[&str]) -> Self {
        for value in values {
            if Self::matches_substr(self.remaining_lowercase(), &value.to_lowercase()) {
                self = self.suggest(value.to_string());
            }
        }
        self
    }

    /// Takes the value only if it satisfies the current builder prefix, and
    /// suggests them.
    #[must_use]
    pub fn filter_and_suggest_one(mut self, value: impl Into<SuggestionText>) -> Self {
        let value = value.into();
        if Self::matches_substr(
            self.remaining_lowercase(),
            &value.cached_text().to_lowercase(),
        ) {
            self = self.suggest(value);
        }
        self
    }

    /// Takes only the values that satisfy the current builder prefix, and
    /// suggests them.
    ///
    /// Example:
    /// - If the builder has `b` and the values are `acacia_boat`, `blue`, and `stick`, only the first two will get counted,
    ///   as `boat` and `blue` start with the letter `b`.
    /// - If the builder has `bl` instead, only `blue` will get counted.
    #[must_use]
    pub fn filter_and_suggest_iter(
        mut self,
        values: impl IntoIterator<Item = impl Into<SuggestionText>>,
    ) -> Self {
        for value in values {
            let value = value.into();
            if Self::matches_substr(
                self.remaining_lowercase(),
                &value.cached_text().to_lowercase(),
            ) {
                self = self.suggest(value);
            }
        }
        self
    }

    #[must_use]
    pub fn matches_substr(pattern: &str, input: &str) -> bool {
        let mut current_str = input;
        while !current_str.starts_with(pattern) {
            match current_str.find(['.', '_', '/', ':']) {
                Some(pos) => current_str = &current_str[(pos + 1)..],
                None => return false,
            }
        }
        true
    }

    /// A helper method to suggest coordinate-related text.
    pub fn suggest_3d_coordinates(
        mut self,
        suggestions: TextCoordinates,
        validator: impl Fn(&str) -> bool,
    ) -> Suggestions {
        let input = self.remaining();
        let coordinate = suggestions.get_coordinate();

        if input.is_empty() {
            let full = format!("{coordinate} {coordinate} {coordinate}");
            if validator(&full) {
                self = self.filter_and_suggest_one(coordinate.to_string());
                self = self.filter_and_suggest_one(format!("{coordinate} {coordinate}"));
                self = self.filter_and_suggest_one(full);
            }
        } else {
            let parts = java_split_space(input);
            let mut split = parts.iter().copied();

            match (split.next(), split.next(), split.next()) {
                (Some(part1), None, None) => {
                    let full = format!("{part1} {coordinate} {coordinate}");
                    if validator(&full) {
                        let partial = format!("{part1} {coordinate}");
                        self = self.filter_and_suggest_one(partial);
                        self = self.filter_and_suggest_one(full);
                    }
                }
                (Some(part1), Some(part2), None) => {
                    let full = format!("{part1} {part2} {coordinate}");
                    if validator(&full) {
                        self = self.filter_and_suggest_one(full);
                    }
                }
                _ => {}
            }
        }

        self.build()
    }

    /// A helper method to suggest coordinate-related text.
    pub fn suggest_2d_coordinates(
        mut self,
        suggestions: TextCoordinates,
        validator: impl Fn(&str) -> bool,
    ) -> Suggestions {
        let input = self.remaining();
        let coordinate = suggestions.get_coordinate();

        if input.is_empty() {
            let full = format!("{coordinate} {coordinate}");
            if validator(&full) {
                self = self.filter_and_suggest_one(coordinate.to_string());
                self = self.filter_and_suggest_one(full);
            }
        } else {
            let parts = java_split_space(input);
            let mut split = parts.iter().copied();

            if let Some(part) = split.next()
                && split.next().is_none()
            {
                let full = format!("{part} {coordinate}");
                if validator(&full) {
                    self = self.filter_and_suggest_one(full);
                }
            }
        }

        self.build()
    }
}

/// Java `String.split(" ")`: trailing empty strings are dropped (vanilla's coordinate suggestions rely on it,
/// so `"~ "` counts as one part).
fn java_split_space(input: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = input.split(' ').collect();
    while parts.last().is_some_and(|p| p.is_empty()) {
        parts.pop();
    }
    parts
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Suggestions {
    pub range: StringRange,
    pub suggestions: Vec<Suggestion>,
}

impl Suggestions {
    /// Constructs a new [`Suggestions`] structure from
    /// a range and [`Suggestion`]s.
    #[must_use]
    pub const fn new(range: StringRange, suggestions: Vec<Suggestion>) -> Self {
        Self { range, suggestions }
    }

    /// Constructs a new [`Suggestions`] of zero size and no range.
    #[must_use]
    pub const fn empty() -> Self {
        Self::new(StringRange::at(0), vec![])
    }

    /// Returns whether this [`Suggestions`] *is* of zero size.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.suggestions.is_empty()
    }

    /// Merges all [`Suggestions`] provided with a command into a single [`Suggestions`].
    #[must_use]
    pub fn merge<I, S>(command: &str, input: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Borrow<Self>,
    {
        let input: Vec<S> = input.into_iter().collect();

        if input.is_empty() {
            return Self::empty();
        } else if input.len() == 1 {
            return input[0].borrow().clone();
        }

        let mut texts = Vec::new();

        for suggestions in &input {
            for suggestion in &suggestions.borrow().suggestions {
                if !texts.contains(&suggestion) {
                    texts.push(suggestion);
                }
            }
        }

        Self::create(command, texts)
    }

    /// Creates a single [`Suggestions`] structure from
    /// many [`Suggestion`]s and a command.
    #[must_use]
    pub fn create<I, S>(command: &str, suggestions: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Borrow<Suggestion>,
    {
        let suggestions: Vec<S> = suggestions.into_iter().collect();

        if suggestions.is_empty() {
            return Self::empty();
        }

        // First, we figure out the range encompassing all suggestions provided.
        let range = suggestions
            .iter()
            .map(|s| s.borrow().range)
            .reduce(StringRange::encompass)
            .expect("Suggestions list is not empty, so range should exist");

        let mut texts = Vec::new();
        for suggestion in &suggestions {
            let suggestion = suggestion.borrow().expand(command, range);
            if !texts.contains(&suggestion) {
                texts.push(suggestion);
            }
        }

        Self::new(range, Self::sort(texts))
    }

    /// Sorts a set of [`Suggestion`]s, in the following precedence:
    ///
    /// 1. If both suggestions are integers, their integral value is compared.
    /// 2. Otherwise, compare their text lexicographically.
    fn sort(suggestions: Vec<Suggestion>) -> Vec<Suggestion> {
        enum PushSide {
            Text,
            Integer,
            Break,
        }

        let mut text_suggestions = Vec::new();
        let mut integer_suggestions = Vec::new();

        let len = suggestions.len();

        for suggestion in suggestions {
            match suggestion.text {
                SuggestionText::Text(text) => {
                    let text_lowercase = text.to_lowercase();
                    text_suggestions.push((
                        text,
                        suggestion.tooltip,
                        suggestion.range,
                        text_lowercase,
                    ));
                }
                SuggestionText::Integer { cached_text, value } => integer_suggestions.push((
                    cached_text,
                    value,
                    suggestion.tooltip,
                    suggestion.range,
                )),
            }
        }

        text_suggestions.sort_by(|a, b| a.3.cmp(&b.3));
        integer_suggestions.sort_unstable_by_key(|x| x.1);

        let mut text_iter = text_suggestions.into_iter().peekable();
        let mut integer_iter = integer_suggestions.into_iter().peekable();

        let mut suggestions = Vec::with_capacity(len);

        loop {
            let text = text_iter.peek();
            let integer = integer_iter.peek();

            let side = match (text, integer) {
                (Some(text), Some(integer)) => match text.0.cmp(&integer.0) {
                    Ordering::Less => PushSide::Text,
                    Ordering::Greater => PushSide::Integer,
                    Ordering::Equal => {
                        tracing::error!("Duplicate suggestion found during merge");
                        PushSide::Text
                    }
                },
                (Some(_), None) => PushSide::Text,
                (None, Some(_)) => PushSide::Integer,
                (None, None) => PushSide::Break,
            };

            match side {
                PushSide::Text => {
                    if let Some(text) = text_iter.next() {
                        suggestions.push(Suggestion {
                            text: SuggestionText::Text(text.0),
                            tooltip: text.1,
                            range: text.2,
                        });
                    }
                }
                PushSide::Integer => {
                    if let Some(text) = integer_iter.next() {
                        suggestions.push(Suggestion {
                            text: SuggestionText::Integer {
                                cached_text: text.0,
                                value: text.1,
                            },
                            tooltip: text.2,
                            range: text.3,
                        });
                    }
                }
                PushSide::Break => break,
            }
        }

        suggestions
    }
}

/// Represents server-side only coordinate suggestions.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextCoordinates {
    /// Represents `^ ^ ^`.
    Local,

    /// Represents `~ ~ ~`.
    Global,
}

impl TextCoordinates {
    /// Get the symbol of a coordinate of this suggestion set.
    #[must_use]
    pub const fn get_coordinate(self) -> &'static str {
        match self {
            Self::Local => "^",
            Self::Global => "~",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SuggestionsBuilder;

    #[test]
    fn lowercase_remainder_follows_the_original_offset() {
        // U+212A (three bytes) lowercases to `k` (one byte), so every later
        // offset differs between the input and its lowercase copy.
        let input = "msg @a[name=\"\u{212a}\",\u{20ac}\u{20ac}";
        let start = input.find(',').unwrap() + 1;
        let builder = SuggestionsBuilder::new(input, 0).create_offset(start);
        assert_eq!(builder.remaining(), "\u{20ac}\u{20ac}");
        assert_eq!(builder.remaining_lowercase(), "\u{20ac}\u{20ac}");

        // U+0130 (two bytes) lowercases to three bytes.
        let input = "\u{130}\u{130} ABC";
        let builder = SuggestionsBuilder::new(input, input.len() - 3);
        assert_eq!(builder.remaining(), "ABC");
        assert_eq!(builder.remaining_lowercase(), "abc");
        let builder = SuggestionsBuilder::new(input, 2);
        assert_eq!(builder.remaining_lowercase(), "i\u{307} abc");

        // The offset is public, so it may change after the builder is made.
        let mut builder = SuggestionsBuilder::new("\u{212a}\u{212a}XY", 0);
        assert_eq!(builder.remaining_lowercase(), "kkxy");
        builder.start = 6;
        assert_eq!(builder.remaining_lowercase(), "xy");
        builder.start = 3;
        assert_eq!(builder.remaining_lowercase(), "kxy");
    }

    #[test]
    fn remainder_offset_inside_a_character_or_past_the_end() {
        let builder = SuggestionsBuilder::new("a\u{20ac}b", 2);
        assert_eq!(builder.remaining(), "\u{20ac}b");
        assert_eq!(builder.remaining_lowercase(), "\u{20ac}b");
        let builder = SuggestionsBuilder::new("abc", 10);
        assert_eq!(builder.remaining(), "");
        assert_eq!(builder.remaining_lowercase(), "");
        // Suggesting from such an offset does not fail either.
        let suggestions = SuggestionsBuilder::new("a\u{20ac}b", 2)
            .filter_and_suggest(&["\u{20ac}bc", "zzz"])
            .build();
        assert_eq!(suggestions.suggestions.len(), 1);
    }

    #[test]
    fn ascii_filtering_is_unchanged() {
        let suggestions = SuggestionsBuilder::new("give BL", 5)
            .filter_and_suggest(&["blue", "acacia_BLock", "stick"])
            .build();
        let texts: Vec<_> = suggestions
            .suggestions
            .iter()
            .map(|s| s.text_as_str().to_string())
            .collect();
        assert_eq!(texts, ["acacia_BLock", "blue"]);
    }
}
