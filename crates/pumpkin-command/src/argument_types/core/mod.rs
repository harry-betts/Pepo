use pumpkin_util::text::TextComponent;

use crate::{
    errors::{command_syntax_error::CommandSyntaxError, error_types::CommandErrorType},
    string_reader::StringReader,
};

pub mod bool;
pub mod double;
pub mod float;
pub mod integer;
pub mod long;
pub mod string;

/// A number printed like Java's `String.valueOf` (what Brigadier puts into its range errors).
pub trait JavaNumber {
    fn java_string(&self) -> String;
}

impl JavaNumber for i32 {
    fn java_string(&self) -> String {
        self.to_string()
    }
}

impl JavaNumber for i64 {
    fn java_string(&self) -> String {
        self.to_string()
    }
}

impl JavaNumber for f32 {
    fn java_string(&self) -> String {
        java_floating_point(f64::from(*self), &format!("{self:e}"))
    }
}

impl JavaNumber for f64 {
    fn java_string(&self) -> String {
        java_floating_point(*self, &format!("{self:e}"))
    }
}

/// `Double.toString`/`Float.toString` from the shortest round-trip digits (`scientific` is Rust's `{:e}`).
fn java_floating_point(value: f64, scientific: &str) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    let (negative, body) = scientific
        .strip_prefix('-')
        .map_or((false, scientific), |rest| (true, rest));
    let (mantissa, exponent) = body.split_once('e').unwrap_or((body, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if (-3..7).contains(&exponent) {
        if exponent >= 0 {
            let int_len = exponent as usize + 1;
            let padded = format!("{digits:0<int_len$}");
            out.push_str(&padded[..int_len]);
            out.push('.');
            let fraction = &padded[int_len..];
            out.push_str(if fraction.is_empty() { "0" } else { fraction });
        } else {
            out.push_str("0.");
            out.push_str(&"0".repeat((-exponent - 1) as usize));
            out.push_str(&digits);
        }
    } else {
        out.push_str(&digits[..1]);
        out.push('.');
        out.push_str(if digits.len() > 1 { &digits[1..] } else { "0" });
        out.push('E');
        out.push_str(&exponent.to_string());
    }
    out
}

/// Helper method for parsing with a reader and returning an [`Err`] if outside the range.
#[inline]
pub fn within_or_err<T>(
    reader: &mut StringReader,
    reader_start: usize,
    value: T,
    min: T,
    max: T,
    too_low_error_type: &'static CommandErrorType<2>,
    too_high_error_type: &'static CommandErrorType<2>,
) -> Result<T, CommandSyntaxError>
where
    T: PartialOrd + JavaNumber + Copy,
{
    if value < min {
        reader.set_cursor(reader_start);
        Err(too_low_error_type.create(
            reader,
            TextComponent::text(min.java_string()),
            TextComponent::text(value.java_string()),
        ))
    } else if value > max {
        reader.set_cursor(reader_start);
        Err(too_high_error_type.create(
            reader,
            TextComponent::text(max.java_string()),
            TextComponent::text(value.java_string()),
        ))
    } else {
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::JavaNumber;

    #[test]
    fn numbers_print_like_java() {
        // values and texts seen in 26.3 range errors (`worldborder set 60000001`)
        assert_eq!(59_999_968.0f64.java_string(), "5.9999968E7");
        assert_eq!(60_000_001.0f64.java_string(), "6.0000001E7");
        assert_eq!(0.001f64.java_string(), "0.001");
        assert_eq!(0.000_1f64.java_string(), "1.0E-4");
        assert_eq!(100.0f64.java_string(), "100.0");
        assert_eq!(1234.5f32.java_string(), "1234.5");
        assert_eq!((-3i32).java_string(), "-3");
    }
}
