//! Units: how each is spelled, what it measures, and its exact size.
//!
//! A unit's text is atoms joined by `*`, a power as `^n`, and one `/` with a single atom or a product in brackets after
//! it: `mm`, `mm^2`, `m/s^2`, `kg/(m*s^2)`, `1/s`. Results are written the same way, with the atoms in the order they
//! first appeared, so a unit written here is read here again.
//!
//! **What is never done.** Two values that measure different things are never combined, and a unit is never dropped. A
//! spelling that is not known is refused, never guessed, and a hint never changes what was written in size or in kind:
//! `mJ` is never answered with `MJ`.
//!
//! **Kept apart on purpose.** An angle is a dimension of its own, and `deg` and `rad` are two, since their ratio is
//! pi/180, which no fraction holds. Each currency is a dimension of its own: no exchange rate is held here. A `degC` or
//! `degF` that is a value's whole unit is a temperature on a scale with an offset ([`crate::temperature`]); anywhere else
//! a degree is a change of temperature. A `K` known to be a change is written `delta_K`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use crate::number::{self, Fraction};

/// The highest power one atom is written with in a unit's text.
const MAX_POWER: i32 = 12;
/// The highest power an atom reaches while a calculation is worked out. Past it the unit has no use and its size, which
/// is a number to that power, would have no bound.
pub(crate) const MAX_POWER_REACHED: i32 = 1000;

/// What an atom measures, in base dimensions with their powers.
pub(crate) type Dimension = BTreeMap<&'static str, i32>;

const LENGTH: &str = "length";
const MASS: &str = "mass";
const TIME: &str = "time";
const CURRENT: &str = "current";
const TEMPERATURE: &str = "temperature";
const ANGLE_DEG: &str = "angle in deg";
const ANGLE_RAD: &str = "angle in rad";

type Dims = &'static [(&'static str, i32)];
const AREA: Dims = &[(LENGTH, 2)];
const VOLUME: Dims = &[(LENGTH, 3)];
const FORCE: Dims = &[(LENGTH, 1), (MASS, 1), (TIME, -2)];
const PRESSURE: Dims = &[(LENGTH, -1), (MASS, 1), (TIME, -2)];
const ENERGY: Dims = &[(LENGTH, 2), (MASS, 1), (TIME, -2)];
const POWER: Dims = &[(LENGTH, 2), (MASS, 1), (TIME, -3)];
const CHARGE: Dims = &[(CURRENT, 1), (TIME, 1)];
const VOLTAGE: Dims = &[(CURRENT, -1), (LENGTH, 2), (MASS, 1), (TIME, -3)];
const RESISTANCE: Dims = &[(CURRENT, -2), (LENGTH, 2), (MASS, 1), (TIME, -3)];
const CAPACITANCE: Dims = &[(CURRENT, 2), (LENGTH, -2), (MASS, -1), (TIME, 4)];
const INDUCTANCE: Dims = &[(CURRENT, -2), (LENGTH, 2), (MASS, 1), (TIME, -2)];
const FREQUENCY: Dims = &[(TIME, -1)];

/// Each spelling, what it measures in words, its exact size in metres, kilograms, seconds, amperes and kelvins (or in
/// the first unit of its own dimension), and what it measures. The order is the order units are offered in.
const TABLE: &[(&str, &str, &str, Dims)] = &[
    ("m", "length", "1", &[(LENGTH, 1)]),
    ("km", "length", "1000", &[(LENGTH, 1)]),
    ("cm", "length", "0.01", &[(LENGTH, 1)]),
    ("mm", "length", "0.001", &[(LENGTH, 1)]),
    ("um", "length", "1e-6", &[(LENGTH, 1)]),
    ("nm", "length", "1e-9", &[(LENGTH, 1)]),
    ("in", "length", "0.0254", &[(LENGTH, 1)]),
    ("ft", "length", "0.3048", &[(LENGTH, 1)]),
    // A thousandth of an inch.
    ("mil", "length", "0.0000254", &[(LENGTH, 1)]),
    // The international furlong, 660 ft.
    ("furlong", "length", "201.168", &[(LENGTH, 1)]),
    ("kg", "mass", "1", &[(MASS, 1)]),
    ("g", "mass", "0.001", &[(MASS, 1)]),
    ("mg", "mass", "1e-6", &[(MASS, 1)]),
    ("ug", "mass", "1e-9", &[(MASS, 1)]),
    ("t", "mass", "1000", &[(MASS, 1)]),
    ("ct", "mass", "0.0002", &[(MASS, 1)]),
    ("lb", "mass", "0.45359237", &[(MASS, 1)]),
    // The avoirdupois ounce, then the troy ounce, the pennyweight (a twentieth of it) and the grain.
    ("oz", "mass", "0.028349523125", &[(MASS, 1)]),
    ("ozt", "mass", "0.0311034768", &[(MASS, 1)]),
    ("dwt", "mass", "0.00155517384", &[(MASS, 1)]),
    ("grain", "mass", "0.00006479891", &[(MASS, 1)]),
    // The international acre, 43,560 square feet, and the hectare.
    ("acre", "area", "4046.8564224", AREA),
    ("ha", "area", "10000", AREA),
    ("s", "time", "1", &[(TIME, 1)]),
    ("ms", "time", "0.001", &[(TIME, 1)]),
    ("us", "time", "1e-6", &[(TIME, 1)]),
    ("ns", "time", "1e-9", &[(TIME, 1)]),
    ("min", "time", "60", &[(TIME, 1)]),
    ("h", "time", "3600", &[(TIME, 1)]),
    ("d", "time", "86400", &[(TIME, 1)]),
    ("week", "time", "604800", &[(TIME, 1)]),
    ("fortnight", "time", "1209600", &[(TIME, 1)]),
    ("A", "current", "1", &[(CURRENT, 1)]),
    ("kA", "current", "1000", &[(CURRENT, 1)]),
    ("mA", "current", "0.001", &[(CURRENT, 1)]),
    ("uA", "current", "1e-6", &[(CURRENT, 1)]),
    ("nA", "current", "1e-9", &[(CURRENT, 1)]),
    ("pA", "current", "1e-12", &[(CURRENT, 1)]),
    ("V", "voltage", "1", VOLTAGE),
    ("kV", "voltage", "1000", VOLTAGE),
    ("mV", "voltage", "0.001", VOLTAGE),
    ("uV", "voltage", "1e-6", VOLTAGE),
    ("W", "power", "1", POWER),
    ("MW", "power", "1e6", POWER),
    ("kW", "power", "1000", POWER),
    ("mW", "power", "0.001", POWER),
    ("uW", "power", "1e-6", POWER),
    // 12,000 of the Btu below in an hour.
    ("ton_refrigeration", "power", "105505585262/30000000", POWER),
    ("J", "energy", "1", ENERGY),
    ("kJ", "energy", "1000", ENERGY),
    ("MJ", "energy", "1e6", ENERGY),
    ("mJ", "energy", "0.001", ENERGY),
    ("uJ", "energy", "1e-6", ENERGY),
    ("Wh", "energy", "3600", ENERGY),
    ("mWh", "energy", "3.6", ENERGY),
    ("kWh", "energy", "3.6e6", ENERGY),
    ("MWh", "energy", "3.6e9", ENERGY),
    ("eV", "energy", "1.602176634e-19", ENERGY),
    // The International Table Btu (NIST SP 811).
    ("Btu", "energy", "1055.05585262", ENERGY),
    ("coulomb", "charge", "1", CHARGE),
    ("Ah", "charge", "3600", CHARGE),
    ("mAh", "charge", "3.6", CHARGE),
    ("ohm", "resistance", "1", RESISTANCE),
    ("mohm", "resistance", "0.001", RESISTANCE),
    ("kohm", "resistance", "1000", RESISTANCE),
    ("Mohm", "resistance", "1e6", RESISTANCE),
    ("farad", "capacitance", "1", CAPACITANCE),
    ("mF", "capacitance", "0.001", CAPACITANCE),
    ("uF", "capacitance", "1e-6", CAPACITANCE),
    ("nF", "capacitance", "1e-9", CAPACITANCE),
    ("pF", "capacitance", "1e-12", CAPACITANCE),
    ("H", "inductance", "1", INDUCTANCE),
    ("mH", "inductance", "0.001", INDUCTANCE),
    ("uH", "inductance", "1e-6", INDUCTANCE),
    ("Hz", "frequency", "1", FREQUENCY),
    ("mHz", "frequency", "0.001", FREQUENCY),
    ("kHz", "frequency", "1000", FREQUENCY),
    ("MHz", "frequency", "1e6", FREQUENCY),
    ("GHz", "frequency", "1e9", FREQUENCY),
    ("N", "force", "1", FORCE),
    ("kN", "force", "1000", FORCE),
    ("lbf", "force", "4.4482216152605", FORCE),
    ("Pa", "pressure", "1", PRESSURE),
    ("mPa", "pressure", "0.001", PRESSURE),
    ("kPa", "pressure", "1000", PRESSURE),
    ("MPa", "pressure", "1e6", PRESSURE),
    ("GPa", "pressure", "1e9", PRESSURE),
    ("bar", "pressure", "1e5", PRESSURE),
    // A pound-force on a square inch.
    ("psi", "pressure", "44482216152605/6451600000", PRESSURE),
    ("ksi", "pressure", "44482216152605/6451600", PRESSURE),
    ("K", "temperature", "1", &[(TEMPERATURE, 1)]),
    ("degC", "temperature", "1", &[(TEMPERATURE, 1)]),
    ("degF", "temperature", "5/9", &[(TEMPERATURE, 1)]),
    ("delta_degC", "temperature change", "1", &[(TEMPERATURE, 1)]),
    (
        "delta_degF",
        "temperature change",
        "5/9",
        &[(TEMPERATURE, 1)],
    ),
    ("delta_K", "temperature change", "1", &[(TEMPERATURE, 1)]),
    ("L", "volume", "0.001", VOLUME),
    ("mL", "volume", "1e-6", VOLUME),
    ("gal_us", "volume", "0.003785411784", VOLUME),
    ("gal_imp", "volume", "0.00454609", VOLUME),
    ("deg", "angle", "1", &[(ANGLE_DEG, 1)]),
    ("arcmin", "angle", "1/60", &[(ANGLE_DEG, 1)]),
    ("arcsec", "angle", "1/3600", &[(ANGLE_DEG, 1)]),
    ("rad", "angle", "1", &[(ANGLE_RAD, 1)]),
    (PERCENT, "ratio", "1/100", &[]),
    // The ten currencies traded most (BIS Triennial Survey, 2022), by ISO 4217 code.
    ("USD", "money in USD", "1", &[("money in USD", 1)]),
    ("EUR", "money in EUR", "1", &[("money in EUR", 1)]),
    ("JPY", "money in JPY", "1", &[("money in JPY", 1)]),
    ("GBP", "money in GBP", "1", &[("money in GBP", 1)]),
    ("CNY", "money in CNY", "1", &[("money in CNY", 1)]),
    ("AUD", "money in AUD", "1", &[("money in AUD", 1)]),
    ("CAD", "money in CAD", "1", &[("money in CAD", 1)]),
    ("CHF", "money in CHF", "1", &[("money in CHF", 1)]),
    ("HKD", "money in HKD", "1", &[("money in HKD", 1)]),
    ("SGD", "money in SGD", "1", &[("money in SGD", 1)]),
];

const PERCENT: &str = "%";
/// Units that are known and not worked with here yet: a gain in decibels, and power levels.
const NOT_HERE: &[&str] = &["dB", "dBm", "dBW"];

/// One spelling, ready to work with.
struct Atom {
    spelling: &'static str,
    measures: &'static str,
    size: Fraction,
    dimension: Dimension,
}

static ATOMS: LazyLock<Vec<Atom>> = LazyLock::new(|| {
    let atom = |(spelling, measures, size, dims): &(&'static str, &'static str, &str, Dims)| Atom {
        spelling,
        measures,
        // Every size in the table is a number, held by a test of this file.
        size: number::read(size).unwrap_or_else(|_| Fraction::one()),
        dimension: dims.iter().copied().collect(),
    };
    TABLE.iter().map(atom).collect()
});

fn find(spelling: &str) -> Option<usize> {
    ATOMS.iter().position(|a| a.spelling == spelling)
}

/// A unit: atoms with their powers, in the order they first appeared. Empty is a plain number.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Unit(Vec<(usize, i32)>);

/// Why a unit's text is not read.
#[derive(Debug)]
pub(crate) enum NotAUnit {
    /// What is wrong with it.
    Wrong(String),
    /// A unit that is known and not worked with here yet.
    NotHere(&'static str),
}

/// A power past [`MAX_POWER_REACHED`].
#[derive(Debug)]
pub(crate) struct PowerTooHigh;

fn one(spelling: &str) -> Unit {
    Unit(find(spelling).map(|at| (at, 1)).into_iter().collect())
}

pub(crate) fn kelvin() -> Unit {
    one("K")
}

pub(crate) fn kelvin_change() -> Unit {
    one("delta_K")
}

impl Unit {
    pub(crate) fn plain() -> Self {
        Self::default()
    }

    pub(crate) fn is_plain(&self) -> bool {
        self.0.is_empty()
    }

    fn atoms(&self) -> impl Iterator<Item = (&'static Atom, i32)> + '_ {
        self.0.iter().map(|&(at, power)| (&ATOMS[at], power))
    }

    /// The one spelling this unit is, to the power 1.
    fn single(&self) -> Option<&'static str> {
        match self.0.as_slice() {
            [(at, 1)] => Some(ATOMS[*at].spelling),
            _ => None,
        }
    }

    // ------------------------------------------------------------------------------------------------- reading

    /// A unit from its text; an empty text is a plain number.
    pub(crate) fn read(text: &str) -> Result<Self, NotAUnit> {
        let whole = text.trim();
        let wrong = |said: String| Err(NotAUnit::Wrong(said));
        if whole.is_empty() {
            return Ok(Self::plain());
        }
        if whole.chars().count() > 80 {
            return wrong("a unit is at most 80 characters".into());
        }
        if NEAR_MISSES.iter().any(|(from, _)| *from == whole) || said_of_ambiguous(whole).is_some()
        {
            return Err(unknown(whole, whole));
        }
        if whole.matches('/').count() > 1 {
            return wrong(format!(
                "\"{whole}\" has more than one \"/\"; write one, with a product in brackets after it, e.g. \"kg/(m*s^2)\""
            ));
        }
        let (above, below) = whole.split_once('/').unwrap_or((whole, ""));
        let mut pairs = Vec::new();
        if above != "1" {
            for part in above.split('*') {
                pairs.push(read_atom(part, whole)?);
            }
        }
        if below.is_empty() {
            if above == "1" {
                return wrong(format!(
                    "\"{whole}\" is not a unit; a plain number has no unit at all"
                ));
            }
        } else {
            let inside = match below.strip_prefix('(').and_then(|b| b.strip_suffix(')')) {
                Some(inside) => inside,
                None if below.contains(['*', '(', ')']) => {
                    return wrong(format!(
                        "\"{whole}\": after \"/\", put a product in brackets, e.g. \"kg/(m*s^2)\""
                    ));
                }
                None => below,
            };
            for part in inside.split('*') {
                let (at, power) = read_atom(part, whole)?;
                pairs.push((at, -power));
            }
        }
        let many = pairs.len() > 1;
        let mut unit = Self::plain();
        for (at, power) in pairs {
            unit.add(at, power);
        }
        unit.0.retain(|(_, power)| *power != 0);
        Ok(if many { unit.into_change(true) } else { unit })
    }

    fn add(&mut self, at: usize, power: i32) {
        match self.0.iter_mut().find(|(a, _)| *a == at) {
            Some((_, held)) => *held += power,
            None => self.0.push((at, power)),
        }
    }

    // ------------------------------------------------------------------------------------------------- writing

    pub(crate) fn text(&self) -> String {
        self.written("1", "*", ("(", ")"), |spelling, power| match power {
            1 => spelling.to_string(),
            n => format!("{spelling}^{n}"),
        })
    }

    pub(crate) fn latex(&self) -> String {
        self.written(
            "1",
            r"\cdot ",
            (r"\left(", r"\right)"),
            |spelling, power| {
                let name = spelling.replace('%', r"\%").replace('_', r"\_");
                let power = if power == 1 {
                    String::new()
                } else {
                    format!("^{{{power}}}")
                };
                format!(r"\mathrm{{{name}}}{power}")
            },
        )
    }

    fn written(
        &self,
        nothing: &str,
        times: &str,
        brackets: (&str, &str),
        atom: impl Fn(&str, i32) -> String,
    ) -> String {
        if self.is_plain() {
            return String::new();
        }
        let side = |above: bool| -> Vec<String> {
            self.atoms()
                .filter(|(_, p)| (*p > 0) == above)
                .map(|(a, p)| atom(a.spelling, p.abs()))
                .collect()
        };
        let (above, below) = (side(true), side(false));
        let top = if above.is_empty() {
            nothing.to_string()
        } else {
            above.join(times)
        };
        match below.as_slice() {
            [] => top,
            [only] => format!("{top}/{only}"),
            many => format!("{top}/{}{}{}", brackets.0, many.join(times), brackets.1),
        }
    }

    /// The unit as a message names it.
    pub(crate) fn shown(&self) -> String {
        if self.is_plain() {
            "a plain number (no unit)".into()
        } else {
            self.text()
        }
    }

    /// What it measures, in words.
    pub(crate) fn measures(&self) -> String {
        if let [(at, 1)] = self.0.as_slice() {
            return ATOMS[*at].measures.into();
        }
        let dims = self.dimension();
        if dims.is_empty() {
            return if self.is_plain() {
                "a plain number"
            } else {
                "a plain ratio"
            }
            .into();
        }
        let said = |(d, p): (&&str, &i32)| {
            if *p == 1 {
                (*d).to_string()
            } else {
                format!("{d}^{p}")
            }
        };
        dims.iter().map(said).collect::<Vec<_>>().join(" ")
    }

    // ----------------------------------------------------------------------------------- size, and what it measures

    pub(crate) fn dimension(&self) -> Dimension {
        let mut total = Dimension::new();
        for (atom, power) in self.atoms() {
            for (d, p) in &atom.dimension {
                *total.entry(d).or_default() += p * power;
            }
        }
        total.retain(|_, p| *p != 0);
        total
    }

    /// Its exact size, in the units the table is written in.
    pub(crate) fn size(&self) -> Fraction {
        self.atoms().fold(Fraction::one(), |size, (atom, power)| {
            size.times(&atom.size.to_the(power.into()))
        })
    }

    /// Its currencies, by their codes.
    pub(crate) fn currencies(&self) -> Vec<&'static str> {
        self.atoms()
            .filter(|(a, _)| a.measures.starts_with("money"))
            .map(|(a, _)| a.spelling)
            .collect()
    }

    /// Whether this unit and another differ only in that one counts an angle in deg and the other in rad.
    pub(crate) fn differs_by_pi(&self, other: &Self) -> bool {
        let split = |unit: &Self| {
            let mut dims = unit.dimension();
            let deg = dims.remove(ANGLE_DEG).unwrap_or(0);
            let rad = dims.remove(ANGLE_RAD).unwrap_or(0);
            (deg, deg + rad, dims)
        };
        let ((deg, angles, rest), (deg_o, angles_o, rest_o)) = (split(self), split(other));
        rest == rest_o && angles == angles_o && deg != deg_o
    }

    /// Whether one of the two counts an angle in deg and the other in rad.
    pub(crate) fn mixes_deg_and_rad(&self, other: &Self) -> bool {
        let holds = |d: &str| {
            self.atoms()
                .chain(other.atoms())
                .any(|(a, _)| a.dimension.contains_key(d))
        };
        holds(ANGLE_DEG) && holds(ANGLE_RAD)
    }

    // ------------------------------------------------------------------------------------------------ temperature

    /// `degC` or `degF` when a value with this unit is a temperature on that scale: the scale is its whole unit.
    pub(crate) fn scale(&self) -> Option<&'static str> {
        self.single().filter(|s| matches!(*s, "degC" | "degF"))
    }

    /// Where its scale's zero is, in K. Asked only of a unit that is a scale.
    pub(crate) fn zero_in_kelvin(&self) -> Fraction {
        let zero = if self.scale() == Some("degF") {
            "45967/180"
        } else {
            "273.15"
        };
        number::read(zero).unwrap_or_else(|_| Fraction::zero())
    }

    /// The change of temperature with the same size as this scale's degree.
    pub(crate) fn change_of_scale(&self) -> Self {
        match self.scale() {
            Some("degC") => one("delta_degC"),
            Some(_) => one("delta_degF"),
            None => self.clone(),
        }
    }

    /// A unit worked out as a bare `degC` or `degF` is a change of temperature, never a reading. So is a bare `K` that
    /// came out of a compound: 2.5 K/W times 4 W is a change of 10 K.
    fn into_change(self, compound: bool) -> Self {
        if self.scale().is_some() {
            self.change_of_scale()
        } else if compound && self == kelvin() {
            kelvin_change()
        } else {
            self
        }
    }

    /// The unit a conversion writes its result in: the one asked for, but a change of temperature stays a change in K.
    pub(crate) fn converted_to(&self, to: &Self) -> Self {
        let k = kelvin();
        if *to == k && *self != k && self.scale().is_none() && self.dimension() == k.dimension() {
            return kelvin_change();
        }
        to.clone()
    }

    // ------------------------------------------------------------------------------------------------- arithmetic

    /// The unit of a product, and the exact number the value takes with it. An atom on the right that measures what one
    /// on the left does is turned into it, so 2 m times 3 mm is in m^2. A `%` goes into the number unless the result is
    /// a plain percentage.
    pub(crate) fn times(&self, right: &Self) -> Result<(Self, Fraction), PowerTooHigh> {
        let mut out = self.clone();
        let mut scale = Fraction::one();
        for &(at, power) in &right.0 {
            if out.0.iter().any(|(a, _)| *a == at) {
                out.add(at, power);
                continue;
            }
            let atom = &ATOMS[at];
            let same = |(a, _): &&(usize, i32)| {
                !atom.dimension.is_empty() && ATOMS[*a].dimension == atom.dimension
            };
            let twin = out.0.iter().find(same).map(|(a, _)| *a);
            if let Some(twin) = twin {
                scale = scale.times(&atom.size.over(&ATOMS[twin].size).to_the(power.into()));
                out.add(twin, power);
            } else {
                out.0.push((at, power));
            }
        }
        out.0.retain(|(_, power)| *power != 0);
        let (unit, fold) = out.checked()?.percent_folded();
        // A bare K scaled by a plain number is still what it was; one that came through a compound is a change.
        let k = kelvin();
        let straight = (self.percent_folded().0 == k && right.only_percent())
            || (self.only_percent() && right.percent_folded().0 == k);
        Ok((unit.into_change(!straight), scale.times(&fold)))
    }

    fn checked(self) -> Result<Self, PowerTooHigh> {
        if self.0.iter().any(|(_, p)| p.abs() > MAX_POWER_REACHED) {
            Err(PowerTooHigh)
        } else {
            Ok(self)
        }
    }

    fn only_percent(&self) -> bool {
        self.atoms().all(|(a, _)| a.spelling == PERCENT)
    }

    /// The unit with its `%` taken into the number, and that number; a plain percentage stays as it is.
    fn percent_folded(&self) -> (Self, Fraction) {
        if self.single() == Some(PERCENT) {
            return (self.clone(), Fraction::one());
        }
        self.without_percent()
    }

    /// The unit with every `%` taken into the number, and that number.
    pub(crate) fn without_percent(&self) -> (Self, Fraction) {
        let Some((atom, power)) = self.atoms().find(|(a, _)| a.spelling == PERCENT) else {
            return (self.clone(), Fraction::one());
        };
        let rest = self
            .0
            .iter()
            .copied()
            .filter(|(at, _)| ATOMS[*at].spelling != PERCENT)
            .collect();
        (Self(rest), atom.size.to_the(power.into()))
    }

    pub(crate) fn inverted(&self) -> Self {
        Self(self.0.iter().map(|&(at, power)| (at, -power)).collect())
    }

    /// The unit of a value raised to a whole power, and whether a `%` in it is to be taken into the number first.
    pub(crate) fn to_the(&self, n: i64) -> Result<(Self, bool), PowerTooHigh> {
        let mut out = Vec::new();
        for &(at, power) in &self.0 {
            let power = i64::from(power)
                .checked_mul(n)
                .and_then(|p| i32::try_from(p).ok())
                .ok_or(PowerTooHigh)?;
            if power != 0 {
                out.push((at, power));
            }
        }
        let raised = Self(out).checked()?;
        let (unit, _) = raised.percent_folded();
        let folded = unit != raised;
        Ok((
            unit.into_change(self.percent_folded().0 != kelvin()),
            folded,
        ))
    }

    /// The simpler unit a value worked out is shown in, and the exact number it takes; `None` when it is shown as it is.
    ///
    /// 1. A compound that measures nothing (mm/m) is a plain number.
    /// 2. One exactly the size of a single unit that measures the same is shown in that unit: V/mA is kohm.
    /// 3. One that measures what one of its own atoms does is shown in the first such atom: um^2/m in um.
    pub(crate) fn simpler(&self) -> Option<(Self, Fraction)> {
        if self.0.len() <= 1 {
            return None;
        }
        let (dims, size) = (self.dimension(), self.size());
        if dims.is_empty() {
            return Some((Self::plain(), size));
        }
        let never = |s: &str| {
            matches!(
                s,
                "degC" | "degF" | "delta_degC" | "delta_degF" | "delta_K" | PERCENT
            )
        };
        if let Some(at) = ATOMS
            .iter()
            .position(|a| !never(a.spelling) && a.dimension == dims && a.size == size)
        {
            return Some((Self(vec![(at, 1)]).into_change(true), Fraction::one()));
        }
        let (at, _) = self.0.iter().find(|(at, _)| ATOMS[*at].dimension == dims)?;
        let shown = Self(vec![(*at, 1)]).into_change(true);
        let factor = size.over(&shown.size());
        Some((shown, factor))
    }
}

fn read_atom(part: &str, whole: &str) -> Result<(usize, i32), NotAUnit> {
    let wrong = |said: String| Err(NotAUnit::Wrong(said));
    let not_read = || {
        wrong(format!(
            "\"{whole}\" is not a unit that is read: join units with \"*\", raise them with \"^n\", and divide with one \
             \"/\", e.g. \"mm^2\", \"m/s^2\", \"kg/(m*s^2)\""
        ))
    };
    let (spelling, power) = part.split_once('^').unwrap_or((part, "1"));
    let sign_off = power.strip_prefix('-').unwrap_or(power);
    if spelling.is_empty()
        || spelling.contains(|c: char| c.is_whitespace() || "()".contains(c))
        || sign_off.is_empty()
        || !sign_off.bytes().all(|b| b.is_ascii_digit())
    {
        return not_read();
    }
    if let Some(known) = NOT_HERE.iter().find(|u| **u == spelling) {
        return Err(NotAUnit::NotHere(known));
    }
    let Some(at) = find(spelling) else {
        return Err(unknown(spelling, whole));
    };
    match power.parse::<i32>() {
        Ok(n) if n != 0 && n.abs() <= MAX_POWER => Ok((at, n)),
        _ => wrong(format!(
            "\"{part}\": a power in a unit is a whole number from -{MAX_POWER} to {MAX_POWER}, and not 0"
        )),
    }
}

// ------------------------------------------------------------------------------------------------------------ hints

fn unknown(spelling: &str, whole: &str) -> NotAUnit {
    let hint = hint(spelling)
        .or_else(|| hint(whole))
        .map(|h| format!(". {h}"))
        .unwrap_or_default();
    NotAUnit::Wrong(format!(
        "\"{spelling}\" is not a unit that is known, and an unknown one is refused, never guessed{hint}"
    ))
}

const SYMBOLS: &[&str] = &[
    // The spellings of the table that carry no prefix.
    "m",
    "in",
    "ft",
    "mil",
    "furlong",
    "acre",
    "ha",
    "Btu",
    "ton_refrigeration",
    "g",
    "t",
    "ct",
    "lb",
    "oz",
    "ozt",
    "dwt",
    "grain",
    "s",
    "min",
    "h",
    "d",
    "week",
    "fortnight",
    "A",
    "V",
    "W",
    "J",
    "Wh",
    "eV",
    "coulomb",
    "Ah",
    "ohm",
    "farad",
    "H",
    "Hz",
    "N",
    "lbf",
    "Pa",
    "bar",
    "psi",
    "ksi",
    "K",
    "degC",
    "degF",
    "delta_degC",
    "delta_degF",
    "delta_K",
    "L",
    "gal_us",
    "gal_imp",
    "deg",
    "arcmin",
    "arcsec",
    "rad",
    "%",
    "dB",
    "dBm",
    "dBW",
    "USD",
    "EUR",
    "JPY",
    "GBP",
    "CNY",
    "AUD",
    "CAD",
    "CHF",
    "HKD",
    "SGD",
    // Symbols that are not in the table. A text is read against them too, so that "mS", a millisiemens, is never
    // answered with "ms".
    "C",
    "F",
    "S",
    "T",
    "Wb",
    "mol",
    "cd",
    "lm",
    "lx",
    "Bq",
    "Gy",
    "Sv",
    "kat",
    "sr",
    "Da",
    "au",
    "l",
    "Ω",
    "M",
    "a",
];
const PREFIXES: &[&str] = &[
    "", "Q", "R", "Y", "Z", "E", "P", "T", "G", "M", "k", "h", "da", "d", "c", "m", "u", "n", "p",
    "f", "a", "z", "y", "r", "q",
];

/// Spellings people reach for that are refused, each with the one that means exactly the same.
const NEAR_MISSES: &[(&str, &str)] = &[
    ("micron", "um"),
    ("microns", "um"),
    ("Ω", "ohm"),
    ("mΩ", "mohm"),
    ("kΩ", "kohm"),
    ("MΩ", "Mohm"),
    ("ohms", "ohm"),
    ("coulombs", "coulomb"),
    ("farads", "farad"),
    ("sec", "s"),
    ("secs", "s"),
    ("second", "s"),
    ("seconds", "s"),
    ("hr", "h"),
    ("hrs", "h"),
    ("hour", "h"),
    ("hours", "h"),
    ("mins", "min"),
    ("minute", "min"),
    ("minutes", "min"),
    ("day", "d"),
    ("days", "d"),
    ("weeks", "week"),
    ("fortnights", "fortnight"),
    ("inch", "in"),
    ("inches", "in"),
    ("\"", "in"),
    ("feet", "ft"),
    ("foot", "ft"),
    ("thou", "mil"),
    ("furlongs", "furlong"),
    ("acres", "acre"),
    ("hectare", "ha"),
    ("hectares", "ha"),
    ("Btu_it", "Btu"),
    ("troy_ounce", "ozt"),
    ("troy_ounces", "ozt"),
    ("pennyweight", "dwt"),
    ("pennyweights", "dwt"),
    ("grains", "grain"),
    ("°", "deg"),
    ("degree", "deg"),
    ("degrees", "deg"),
    ("radian", "rad"),
    ("radians", "rad"),
    ("arcminute", "arcmin"),
    ("arcminutes", "arcmin"),
    ("arcsecond", "arcsec"),
    ("arcseconds", "arcsec"),
    ("°C", "degC"),
    ("℃", "degC"),
    ("°F", "degF"),
    ("℉", "degF"),
    ("l", "L"),
    ("ml", "mL"),
    ("litre", "L"),
    ("liter", "L"),
    ("amp", "A"),
    ("amps", "A"),
    ("volt", "V"),
    ("volts", "V"),
    ("watt", "W"),
    ("watts", "W"),
    ("gram", "g"),
    ("grams", "g"),
    ("kilogram", "kg"),
    ("kilograms", "kg"),
    ("tonne", "t"),
    ("lbs", "lb"),
    ("mm2", "mm^2"),
    ("mm3", "mm^3"),
    ("m2", "m^2"),
    ("m3", "m^3"),
    ("cm2", "cm^2"),
    ("cm3", "cm^3"),
    ("mm²", "mm^2"),
    ("mm³", "mm^3"),
    ("m²", "m^2"),
    ("m³", "m^3"),
    ("percent", "%"),
    ("€", "EUR"),
];

/// What is said of a spelling that names more than one unit. None is chosen.
fn said_of_ambiguous(text: &str) -> Option<&'static str> {
    Some(match text {
        "C" => {
            "\"C\" is the coulomb, and is often written for degrees Celsius: write \"degC\" for a temperature, \
             \"delta_degC\" for a change of temperature, or \"coulomb\""
        }
        "F" => {
            "\"F\" is the farad, and is often written for degrees Fahrenheit: write \"degF\" for a temperature, \
             \"delta_degF\" for a change of temperature, or \"farad\""
        }
        "C°" => "write \"degC\" for a temperature or \"delta_degC\" for a change of temperature",
        "F°" => "write \"degF\" for a temperature or \"delta_degF\" for a change of temperature",
        "gr" => "\"gr\" is written for the grain and for the gram: write \"grain\" or \"g\"",
        "gal" | "gallon" | "gallons" => {
            "a gallon is two units: write \"gal_us\" (3.785411784 L) or \"gal_imp\" (4.54609 L)"
        }
        "$" => {
            "\"$\" is the sign of several currencies: write the ISO 4217 code of the one you mean, such as USD"
        }
        "¥" => {
            "\"¥\" is the sign of the yen (JPY) and of the renminbi (CNY): write the code of the one you mean"
        }
        "£" => {
            "\"£\" is the sign of several pounds: write the ISO 4217 code of the one you mean, such as GBP"
        }
        "survey_acre" | "us_survey_acre" | "US_survey_acre" => {
            "the US survey acre differs from the international acre (\"acre\") by 2 parts in a million, and only the \
             international one is held: give a survey area in ft^2 or m^2, from its source"
        }
        "BTU" | "Btu_iso" | "Btu_th" | "british_thermal_unit" => {
            "a Btu is three units, and only the International Table one is held (1055.05585262 J): write \"Btu\" when the \
             source means it, or give the value in J"
        }
        _ => return None,
    })
}

/// What to write instead, when that is certain. The text is read as it was written: its prefix exactly as typed, since a
/// prefix's case is its size, and its symbol in any case. Only when that is one unit, and one that is known, is it named.
fn hint(text: &str) -> Option<String> {
    if let Some(said) = said_of_ambiguous(text) {
        return Some(said.into());
    }
    if let Some((_, to)) = NEAR_MISSES.iter().find(|(from, _)| *from == text) {
        return Some(format!("Write \"{to}\""));
    }
    // The two signs for micro.
    let text = text.replace(['µ', 'μ'], "u");
    if find(&text).is_some() {
        return Some(format!("Write \"{text}\""));
    }
    let same_letters = |a: &str| a.to_lowercase() == text.to_lowercase();
    if !ATOMS.iter().any(|a| same_letters(a.spelling)) {
        return None;
    }
    let case = || {
        Some(
            "Units are case-sensitive: another case can be another size (m is milli, M is mega)"
                .to_string(),
        )
    };
    if text.chars().count() == 1 {
        return case();
    }
    let (mut exact, mut slipped) = (Vec::new(), Vec::new());
    for prefix in PREFIXES {
        let Some(rest) = text.strip_prefix(prefix).filter(|r| !r.is_empty()) else {
            continue;
        };
        for symbol in SYMBOLS
            .iter()
            .filter(|s| s.to_lowercase() == rest.to_lowercase())
        {
            let kind = if *symbol == rest {
                &mut exact
            } else {
                &mut slipped
            };
            kind.push(format!("{prefix}{symbol}"));
        }
    }
    let read = if exact.is_empty() { slipped } else { exact };
    match read.as_slice() {
        [only] if find(only).is_some() => {
            Some(format!("Write \"{only}\" (units are case-sensitive)"))
        }
        _ => case(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(text: &str) -> Unit {
        Unit::read(text).unwrap_or_else(|e| panic!("{text}: {e:?}"))
    }

    fn refused(text: &str) -> String {
        match Unit::read(text) {
            Err(NotAUnit::Wrong(said)) => said,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn every_size_in_the_table_is_a_number_and_every_spelling_stands_once() {
        for (i, (spelling, _, size, _)) in TABLE.iter().enumerate() {
            assert!(
                number::read(size).is_ok_and(|s| !s.is_zero()),
                "{spelling}: {size}"
            );
            assert_eq!(find(spelling), Some(i), "{spelling} stands twice");
        }
        for symbol in NEAR_MISSES {
            assert!(Unit::read(symbol.1).is_ok(), "{symbol:?} points at no unit");
        }
    }

    #[test]
    fn a_unit_is_written_as_it_is_read() {
        for text in [
            "mm",
            "mm^2",
            "m/s^2",
            "kg/(m*s^2)",
            "1/s",
            "N*m",
            "%",
            "USD/h",
            "1/(m*s)",
        ] {
            assert_eq!(unit(text).text(), text);
        }
        assert_eq!(unit("m^-2").text(), "1/m^2");
        assert_eq!(unit("degC*W/W").text(), "delta_degC");
    }

    #[test]
    fn no_two_units_have_the_same_size_and_measure_but_the_temperatures() {
        for (i, a) in ATOMS.iter().enumerate() {
            for b in &ATOMS[i + 1..] {
                let same = a.dimension == b.dimension && a.size == b.size;
                assert!(
                    !same || a.measures.starts_with("temperature"),
                    "{} and {}",
                    a.spelling,
                    b.spelling
                );
            }
        }
    }

    #[test]
    fn a_hint_never_changes_size_or_kind() {
        assert!(refused("khz").contains("Write \"kHz\""));
        assert!(refused("kOhm").contains("Write \"kohm\""));
        assert!(refused("µm").contains("Write \"um\""));
        assert!(refused("inches").contains("Write \"in\""));
        assert!(
            refused("Mj").contains("Write \"MJ\""),
            "the prefix is taken as typed"
        );
        for text in ["mS", "PA", "S", "Kg", "KM"] {
            assert!(
                !refused(text).contains("Write"),
                "{text}: {}",
                refused(text)
            );
        }
        assert!(
            !refused("Nm").contains("Write"),
            "a newton metre is never answered with a nanometre"
        );
        assert!(!refused("parsec").contains("case"));
        assert!(refused("C").contains("coulomb") && refused("C").contains("degC"));
    }

    #[test]
    fn what_is_wrong_with_a_units_text_is_said() {
        assert!(refused("m/s/s").contains("more than one"));
        assert!(refused("m/s*kg").contains("brackets"));
        assert!(refused("m^0").contains("not 0"));
        assert!(refused("m^13").contains("from -12 to 12"));
        assert!(refused("1").contains("no unit at all"));
        assert!(refused("m^").contains("join units"));
        assert!(refused("m*").contains("join units"));
        assert!(refused(&"m*".repeat(41)).contains("at most 80"));
        assert!(matches!(Unit::read("dBm"), Err(NotAUnit::NotHere("dBm"))));
    }

    #[test]
    fn a_power_without_end_is_stopped() {
        let m = unit("m");
        assert!(m.to_the(1001).is_err());
        assert!(m.to_the(i64::MAX).is_err());
        assert!(m.to_the(1000).is_ok_and(|(u, _)| u.times(&m).is_err()));
    }
}
