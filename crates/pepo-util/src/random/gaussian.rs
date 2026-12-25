use super::RandomImpl;

#[derive(Clone, Copy)]
struct DoubleDouble {
    hi: f64,
    lo: f64,
}

impl DoubleDouble {
    const fn from(value: f64) -> Self {
        Self { hi: value, lo: 0.0 }
    }

    fn add(self, other: Self) -> Self {
        let sum = self.hi + other.hi;
        let virtual_other = sum - self.hi;
        let error = (self.hi - (sum - virtual_other)) + (other.hi - virtual_other);
        Self::normalize(sum, error + self.lo + other.lo)
    }

    fn normalize(hi: f64, lo: f64) -> Self {
        let sum = hi + lo;
        Self {
            hi: sum,
            lo: lo - (sum - hi),
        }
    }

    fn mul(self, other: Self) -> Self {
        let product = self.hi * other.hi;
        let error = self.hi.mul_add(other.hi, -product)
            + self.hi * other.lo
            + self.lo * other.hi
            + self.lo * other.lo;
        Self::normalize(product, error)
    }

    fn div(self, other: Self) -> Self {
        let quotient = self.hi / other.hi;
        let remainder = self.add(other.mul(Self::from(-quotient)));
        let correction = (remainder.hi + remainder.lo) / other.hi;
        Self::normalize(quotient, correction)
    }

    fn rounded(self) -> f64 {
        self.hi + self.lo
    }
}

/// Computes ln(x) with enough guard precision to avoid platform libm's
/// one-ulp differences in the Gaussian polar transform.
fn gaussian_log(x: f64) -> f64 {
    let bits = x.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let mantissa = f64::from_bits((bits & ((1u64 << 52) - 1)) | (1023u64 << 52));

    let (mantissa, exponent) = if mantissa > std::f64::consts::SQRT_2 {
        (mantissa * 0.5, exponent + 1)
    } else {
        (mantissa, exponent)
    };

    let denominator = DoubleDouble::from(mantissa).add(DoubleDouble::from(1.0));
    let z = DoubleDouble::from(mantissa - 1.0).div(denominator);
    let z_squared = z.mul(z);
    let mut power = z;
    let mut sum = z;
    for divisor in (3..=37).step_by(2) {
        power = power.mul(z_squared);
        sum = sum.add(power.div(DoubleDouble::from(f64::from(divisor))));
    }
    let log_mantissa = sum.mul(DoubleDouble::from(2.0));

    // The low part preserves the bits lost when ln(2) is rounded to f64.
    #[expect(
        clippy::approx_constant,
        reason = "the high part of a double-double ln 2, with its own low part"
    )]
    let ln_2 = DoubleDouble {
        hi: 0.693_147_180_559_945_3,
        lo: 2.319_046_813_846_299_6e-17,
    };
    log_mantissa
        .add(DoubleDouble::from(f64::from(exponent)).mul(ln_2))
        .rounded()
}

/// A trait extending `RandomImpl` with Gaussian (normal) distribution generation capabilities.
pub trait GaussianGenerator: RandomImpl {
    /// Returns the stored Gaussian value from a previous calculation, if available.
    ///
    /// # Returns
    /// The previously stored Gaussian value, or `None` if no value is stored.
    fn stored_next_gaussian(&self) -> Option<f64>;

    /// Sets the stored Gaussian value for the next call.
    ///
    /// # Arguments
    /// - `value` – The Gaussian value to store, or `None` to clear the storage.
    fn set_stored_next_gaussian(&mut self, value: Option<f64>);

    /// Generates the next Gaussian-distributed random value.
    ///
    /// # Returns
    /// A random value from a standard Gaussian (normal) distribution.
    fn calculate_gaussian(&mut self) -> f64 {
        if let Some(gaussian) = self.stored_next_gaussian() {
            self.set_stored_next_gaussian(None);
            gaussian
        } else {
            loop {
                // Vanilla evaluates these as two operations; `mul_add` changes
                // rounding and can shift the rare Gaussian parity cases.
                let d = self.next_f64() * 2.0 - 1.0;
                let e = self.next_f64() * 2.0 - 1.0;
                let f = d * d + e * e;

                if f < 1f64 && f != 0f64 {
                    let g = (-2f64 * gaussian_log(f) / f).sqrt();
                    self.set_stored_next_gaussian(Some(e * g));
                    return d * g;
                }
            }
        }
    }
}
