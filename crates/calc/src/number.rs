//! Exact numbers: read from text, carried as fractions, written back as text.
//!
//! Every number is a fraction of two whole numbers in lowest terms. No binary fraction is ever made, so 0.1 + 0.2 is
//! exactly 0.3.
//!
//! **How a value is written.** A whole number is written in full. Any other whose decimal ends within
//! [`EXACT_DIGITS_MAX`] significant digits is written exactly ("0.3", "1.602176634e-19"). Any other is written rounded
//! half to even at [`SIGNIFICANT_DIGITS`] digits, with its exact fraction beside it. What is worked out next always
//! takes the exact value, never the rounded text.

use std::cmp::Ordering;

use num_bigint::{BigInt, BigUint, Sign};
use num_integer::Integer;
use num_traits::{One, Signed, Zero};

/// The digits a value is written to where its decimal does not end.
pub(crate) const SIGNIFICANT_DIGITS: usize = 30;
/// The most significant digits a decimal that ends is written with.
pub(crate) const EXACT_DIGITS_MAX: usize = 40;
/// The longest text one number is read from.
pub(crate) const MAX_NUMBER_TEXT: usize = 80;
/// The largest power of ten a number is read with, either way.
pub(crate) const MAX_EXPONENT: i64 = 1000;

/// An exact number: a fraction in lowest terms, its lower part above zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fraction {
    num: BigInt,
    den: BigInt,
}

pub(crate) fn ten_to(n: usize) -> BigInt {
    BigInt::from(10u32).pow(u32::try_from(n).unwrap_or(u32::MAX))
}

/// How many decimal digits a whole number has, its sign left out; 1 for zero.
pub(crate) fn digits(n: &BigInt) -> usize {
    let n = n.magnitude();
    if *n < BigUint::from(10u32) {
        return 1;
    }
    // 2^(bits-1) <= n, and 30102/100000 is just under log10(2): never above the count.
    let mut d = usize::try_from((n.bits() - 1) * 30_102 / 100_000 + 1).unwrap_or(usize::MAX);
    let mut p = ten_to(d).magnitude().clone();
    while *n >= p {
        d += 1;
        p *= 10u32;
    }
    d
}

impl Fraction {
    pub(crate) fn new(num: BigInt, den: BigInt) -> Self {
        debug_assert!(
            !den.is_zero(),
            "a fraction is made only over a number that is not zero"
        );
        let g = num.gcd(&den);
        let (mut num, mut den) = if g.is_one() {
            (num, den)
        } else {
            (num / &g, den / &g)
        };
        if den.is_negative() {
            num = -num;
            den = -den;
        }
        Self { num, den }
    }

    pub(crate) fn whole(n: impl Into<BigInt>) -> Self {
        Self {
            num: n.into(),
            den: BigInt::one(),
        }
    }

    pub(crate) fn zero() -> Self {
        Self::whole(0)
    }

    pub(crate) fn one() -> Self {
        Self::whole(1)
    }

    pub(crate) fn num(&self) -> &BigInt {
        &self.num
    }

    pub(crate) fn den(&self) -> &BigInt {
        &self.den
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.num.is_zero()
    }

    pub(crate) fn is_one(&self) -> bool {
        self.num.is_one() && self.den.is_one()
    }

    pub(crate) fn is_whole(&self) -> bool {
        self.den.is_one()
    }

    pub(crate) fn is_negative(&self) -> bool {
        self.num.is_negative()
    }

    pub(crate) fn plus(&self, other: &Self) -> Self {
        if self.is_whole() && other.is_whole() {
            return Self::whole(&self.num + &other.num);
        }
        Self::new(
            &self.num * &other.den + &other.num * &self.den,
            &self.den * &other.den,
        )
    }

    pub(crate) fn minus(&self, other: &Self) -> Self {
        self.plus(&other.negated())
    }

    pub(crate) fn times(&self, other: &Self) -> Self {
        if self.is_one() {
            return other.clone();
        }
        if other.is_one() {
            return self.clone();
        }
        Self::new(&self.num * &other.num, &self.den * &other.den)
    }

    /// `other` is not zero: who calls has asked.
    pub(crate) fn over(&self, other: &Self) -> Self {
        if other.is_one() {
            return self.clone();
        }
        Self::new(&self.num * &other.den, &self.den * &other.num)
    }

    pub(crate) fn negated(&self) -> Self {
        Self {
            num: -&self.num,
            den: self.den.clone(),
        }
    }

    pub(crate) fn absolute(&self) -> Self {
        Self {
            num: self.num.abs(),
            den: self.den.clone(),
        }
    }

    /// To a whole power. A fraction in lowest terms stays in them. Zero is not raised to a negative power: who calls
    /// has asked.
    pub(crate) fn to_the(&self, n: i64) -> Self {
        let k = u32::try_from(n.unsigned_abs()).unwrap_or(u32::MAX);
        let (num, den) = (self.num.pow(k), self.den.pow(k));
        if n >= 0 {
            return Self { num, den };
        }
        if num.is_negative() {
            Self {
                num: -den,
                den: -num,
            }
        } else {
            Self { num: den, den: num }
        }
    }

    /// The greatest whole number at or below it.
    pub(crate) fn floor(&self) -> BigInt {
        self.num.div_floor(&self.den)
    }

    /// How large it is to work with, in 64-bit words, both parts together.
    pub(crate) fn words(&self) -> u64 {
        self.num.bits() / 64 + self.den.bits() / 64 + 2
    }
}

impl PartialOrd for Fraction {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Fraction {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.den == other.den {
            return self.num.cmp(&other.num);
        }
        (&self.num * &other.den).cmp(&(&other.num * &self.den))
    }
}

// ---------------------------------------------------------------------------------------------------------- reading

/// Splits a value's text into its number and what follows it. `None` when it does not start with a number.
pub(crate) fn number_then_rest(text: &str) -> Option<(&str, &str)> {
    let t = text.trim_start();
    let b = t.as_bytes();
    let digits_from = |mut i: usize| {
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let start = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let whole = digits_from(start);
    // A fraction of whole numbers. "1/0.725" is arithmetic, never the fraction 1/0.
    if whole > start && b.get(whole) == Some(&b'/') {
        let end = digits_from(whole + 1);
        if end > whole + 1 && b.get(end) != Some(&b'.') {
            return Some((&t[..end], &t[end..]));
        }
    }
    let mut end = whole;
    if b.get(whole) == Some(&b'.') {
        let after = digits_from(whole + 1);
        if whole > start || after > whole + 1 {
            end = after;
        }
    }
    if end == start {
        return None;
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let sign = end + 1 + usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        let after = digits_from(sign);
        if after > sign {
            end = after;
        }
    }
    Some((&t[..end], &t[end..]))
}

/// The number a text is, or what is wrong with it.
pub(crate) fn read(text: &str) -> Result<Fraction, String> {
    let t = text.trim();
    if t.len() > MAX_NUMBER_TEXT {
        return Err(format!("a number is at most {MAX_NUMBER_TEXT} characters"));
    }
    let not_one = || {
        format!(
            "\"{t}\" is not a number; write a decimal like \"0.1\" or \"-2.5e3\", or a fraction like \"1/3\""
        )
    };
    if number_then_rest(t).is_none_or(|(_, rest)| !rest.is_empty()) {
        return Err(not_one());
    }
    let whole = |s: &str| s.parse::<BigInt>().map_err(|_| not_one());
    if let Some((num, den)) = t.split_once('/') {
        let den = whole(den)?;
        if den.is_zero() {
            return Err(format!("\"{t}\" divides by zero"));
        }
        return Ok(Fraction::new(whole(num)?, den));
    }
    let (mantissa, exponent) = t.split_once(['e', 'E']).unwrap_or((t, "0"));
    let (before, after) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let n = whole(&format!("{before}{after}"))?;
    let too_far = || {
        format!(
            "\"{t}\" is beyond 1e{MAX_EXPONENT}, the largest power of ten a number is read with"
        )
    };
    let last = exponent.parse::<i64>().map_err(|_| too_far())?
        - i64::try_from(after.len()).unwrap_or(i64::MAX);
    let first = last + i64::try_from(digits(&n)).unwrap_or(i64::MAX) - 1;
    if first.abs() > MAX_EXPONENT {
        return Err(too_far());
    }
    let power = ten_to(usize::try_from(last.unsigned_abs()).unwrap_or(usize::MAX));
    Ok(if last >= 0 {
        Fraction::whole(n * power)
    } else {
        Fraction::new(n, power)
    })
}

// ---------------------------------------------------------------------------------------------------------- writing

/// A decimal that ends: its significant digits (no zero at either end, but for zero itself), times a power of ten.
struct Decimal {
    negative: bool,
    digits: String,
    exponent: i64,
}

impl Decimal {
    fn new(whole: &BigInt, exponent: i64) -> Self {
        let text = whole.magnitude().to_string();
        let kept = text.trim_end_matches('0');
        if kept.is_empty() {
            return Self {
                negative: false,
                digits: "0".into(),
                exponent: 0,
            };
        }
        let dropped = i64::try_from(text.len() - kept.len()).unwrap_or(0);
        Self {
            negative: whole.sign() == Sign::Minus,
            digits: kept.to_string(),
            exponent: exponent + dropped,
        }
    }

    /// Plain near 1, with a power of ten far from it.
    fn text(&self) -> String {
        let len = i64::try_from(self.digits.len()).unwrap_or(i64::MAX);
        let first = self.exponent + len - 1;
        let sign = if self.negative { "-" } else { "" };
        let zeros = |n: i64| "0".repeat(usize::try_from(n).unwrap_or(0));
        if !(-7..21).contains(&first) {
            let (one, rest) = self.digits.split_at(1);
            let point = if rest.is_empty() { "" } else { "." };
            return format!("{sign}{one}{point}{rest}e{first:+}");
        }
        if self.exponent >= 0 {
            return format!("{sign}{}{}", self.digits, zeros(self.exponent));
        }
        if first < 0 {
            return format!("{sign}0.{}{}", zeros(-first - 1), self.digits);
        }
        let (before, after) = self
            .digits
            .split_at(usize::try_from(first + 1).unwrap_or(0));
        format!("{sign}{before}.{after}")
    }
}

/// `j` when `n` is 5 to the power `j`.
fn power_of_five(n: &BigInt) -> Option<u32> {
    if n.is_one() {
        return Some(0);
    }
    // 5^j has floor(j * log2(5)) + 1 bits, and 2321929/1000000 is just over log2(5).
    let j = u32::try_from((n.bits() - 1) * 1_000_000 / 2_321_929).ok()?;
    (j..=j + 2).find(|k| BigInt::from(5u32).pow(*k) == *n)
}

/// The value as a decimal, when it ends within [`EXACT_DIGITS_MAX`] significant digits.
fn short_decimal(q: &Fraction) -> Option<Decimal> {
    let within = |d: Decimal| (d.digits.len() <= EXACT_DIGITS_MAX).then_some(d);
    if q.is_whole() {
        return within(Decimal::new(&q.num, 0));
    }
    let twos = q.den.magnitude().trailing_zeros().unwrap_or(0);
    let fives = u64::from(power_of_five(&(&q.den >> twos))?);
    // q = m / 10^k with m = num * 10^k / den. num shares nothing with den, so m ends in no zero and its digits are q's.
    let k = twos.max(fives);
    // How many bits m has at least. One far too long is not worked out.
    let bits = q.num.bits() + (k - twos) + (k - fives) * 2;
    if bits > 200 {
        return None;
    }
    let m = &q.num
        * (BigInt::one() << (k - twos))
        * BigInt::from(5u32).pow(u32::try_from(k - fives).ok()?);
    within(Decimal::new(&m, -i64::try_from(k).ok()?))
}

/// The value rounded half to even at [`SIGNIFICANT_DIGITS`] digits. Never asked for zero.
fn rounded(q: &Fraction) -> Decimal {
    let num = q.num.abs();
    let keep = i64::try_from(SIGNIFICANT_DIGITS).unwrap_or(0);
    let long = |n: &BigInt| i64::try_from(digits(n)).unwrap_or(i64::MAX);
    // Scaled so that the quotient has two or three digits more than are kept.
    let shift = keep + 2 - (long(&num) - long(&q.den));
    let scale = ten_to(usize::try_from(shift.unsigned_abs()).unwrap_or(usize::MAX));
    let (quotient, rest) = if shift >= 0 {
        (num * scale).div_rem(&q.den)
    } else {
        num.div_rem(&(&q.den * scale))
    };
    // One digit more says whether anything is left, so that a half is a half only when nothing is.
    let more = quotient * 10 + i32::from(!rest.is_zero());
    let drop = usize::try_from(long(&more) - keep).unwrap_or(0);
    let unit = ten_to(drop);
    let (mut kept, left) = more.div_rem(&unit);
    match (left * 2i32).cmp(&unit) {
        Ordering::Greater => kept += 1,
        Ordering::Equal if kept.is_odd() => kept += 1,
        _ => {}
    }
    let kept = if q.is_negative() { -kept } else { kept };
    Decimal::new(&kept, i64::try_from(drop).unwrap_or(0) - shift - 1)
}

/// The value's text, and its exact fraction where that text is rounded.
pub(crate) fn write(q: &Fraction) -> (String, Option<String>) {
    let short = short_decimal(q);
    if q.is_whole() {
        return match short {
            // A long whole number with few digits that are not zero: 1e+5000.
            Some(d) if digits(&q.num) > EXACT_DIGITS_MAX => (d.text(), None),
            _ => (q.num.to_string(), None),
        };
    }
    match short {
        Some(d) => (d.text(), None),
        None => (rounded(q).text(), Some(format!("{}/{}", q.num, q.den))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(text: &str) -> (String, Option<String>) {
        write(&read(text).expect("a number"))
    }

    #[test]
    fn a_decimal_that_ends_is_written_exactly() {
        for (given, said) in [
            ("0.1", "0.1"),
            ("-2.5e3", "-2500"),
            ("1.602176634e-19", "1.602176634e-19"),
            ("0.0000001", "0.0000001"),
            ("0.00000001", "1e-8"),
            ("1e20", "100000000000000000000"),
            ("1e60", "1e+60"),
            (".5", "0.5"),
            ("5.", "5"),
            ("1/8", "0.125"),
            ("-0", "0"),
            ("+7", "7"),
        ] {
            assert_eq!(written(given), (said.to_string(), None), "{given}");
        }
    }

    #[test]
    fn a_decimal_that_does_not_end_is_rounded_and_given_exactly_beside() {
        assert_eq!(
            written("1/3"),
            (
                "0.333333333333333333333333333333".into(),
                Some("1/3".into())
            )
        );
        assert_eq!(
            written("-2/3"),
            (
                "-0.666666666666666666666666666667".into(),
                Some("-2/3".into())
            )
        );
        assert_eq!(written("200/3").0, "66.6666666666666666666666666667");
    }

    #[test]
    fn a_half_is_rounded_to_even_and_only_when_nothing_is_left() {
        // 41 significant digits, so it is rounded at 30: the 31st is a 5 and nothing or something follows it.
        let half = |tail: &str| {
            let n: BigInt = format!("12345678901234567890123456789{tail}")
                .parse()
                .expect("whole");
            let long = digits(&n);
            rounded(&Fraction::new(n, ten_to(long))).text()
        };
        assert_eq!(half("250000000000"), "0.123456789012345678901234567892");
        assert_eq!(half("350000000000"), "0.123456789012345678901234567894");
        assert_eq!(half("250000000001"), "0.123456789012345678901234567893");
    }

    #[test]
    fn a_text_that_is_no_number_says_so() {
        assert!(read("1/0").unwrap_err().contains("divides by zero"));
        assert!(read("1e1001").unwrap_err().contains("beyond"));
        assert!(
            read("1e99999999999999999999")
                .unwrap_err()
                .contains("beyond")
        );
        assert!(read("abc").unwrap_err().contains("not a number"));
        assert!(read("").unwrap_err().contains("not a number"));
        assert!(read(&"1".repeat(81)).unwrap_err().contains("at most 80"));
    }

    #[test]
    fn a_number_is_split_from_what_follows_it() {
        assert_eq!(number_then_rest("1.4 mm"), Some(("1.4", " mm")));
        assert_eq!(number_then_rest("3eV"), Some(("3", "eV")));
        assert_eq!(number_then_rest("1/3 m"), Some(("1/3", " m")));
        assert_eq!(number_then_rest("1/0.725"), Some(("1", "/0.725")));
        assert_eq!(number_then_rest("(3+4)"), None);
        assert_eq!(number_then_rest("."), None);
        assert_eq!(number_then_rest("-"), None);
    }

    #[test]
    fn the_digits_of_a_whole_number_are_counted() {
        for n in 0..60usize {
            assert_eq!(digits(&ten_to(n)), n + 1);
            assert_eq!(digits(&(ten_to(n) - 1)), n.max(1));
        }
    }

    #[test]
    fn a_power_below_zero_turns_the_fraction_over_and_keeps_the_sign_above() {
        let q = read("-2/3").expect("a number").to_the(-3);
        assert_eq!(
            (q.num.to_string(), q.den.to_string()),
            ("-27".into(), "8".into())
        );
    }
}
