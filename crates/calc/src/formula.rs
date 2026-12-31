//! A formula written as text, read into steps.
//!
//! Loosest first: `or`; `xor`; `and`; `not`; the comparisons `==` `!=` `<` `<=` `>` `>=`; `+` and `-`; `*`, `/` and
//! `mod`; a minus in front; `^`. Brackets, `|x|`, and any operator by its name: `min(a, b)`, `convert(a / b, h)`,
//! `round(x, places=2, mode=half_up)`.
//!
//! What could be read two ways is refused and never settled here: `2 x`, `a^b^c`, `a < b < c`. A number with a unit is
//! an input with a name, so that it can say where it came from.

use serde_json::Value;

use crate::steps::{
    self, Answers, MAX_ARGS, MAX_STEPS, Step, Steps, WRITTEN_IN_THE_FORMULA, What, Worker,
};
use crate::{Formula, NotRead};

const MAX_FORMULA: usize = 4000;
const MAX_DEPTH: usize = 100;
/// Words with a meaning of their own, so no input has them for a name.
const WORDS: &[&str] = &["and", "or", "xor", "not", "mod", "true", "false"];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(String),
    Name(String),
    Sign(&'static str),
    /// A character with no meaning in a formula, though it may have one in a unit: `%`, `°`.
    Other(char),
}

struct Placed {
    token: Token,
    /// Where it starts and ends in the text, in bytes.
    from: usize,
    to: usize,
}

const SIGNS: &[(&str, &str)] = &[
    ("==", "=="),
    ("!=", "!="),
    ("<=", "<="),
    (">=", ">="),
    ("≤", "<="),
    ("≥", ">="),
    ("≠", "!="),
    ("<", "<"),
    (">", ">"),
    ("**", "^"),
    ("+", "+"),
    ("-", "-"),
    ("−", "-"),
    ("*", "*"),
    ("×", "*"),
    ("·", "*"),
    ("/", "/"),
    ("÷", "/"),
    ("^", "^"),
    ("(", "("),
    (")", ")"),
    ("|", "|"),
    (",", ","),
    (";", ","),
    ("=", "="),
];

fn wrong<T>(problem: impl Into<String>) -> Result<T, NotRead> {
    Err(NotRead::wrong("formula", problem))
}

fn tokens(text: &str) -> Vec<Placed> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let from = at;
        let token = if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        } else if c.is_ascii_digit()
            || (c == '.' && rest[1..].starts_with(|d: char| d.is_ascii_digit()))
        {
            let long = decimal(rest.as_bytes());
            at += long;
            Token::Number(rest[..long].to_string())
        } else if c.is_ascii_alphabetic() || c == '_' {
            let long = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
                .unwrap_or(rest.len());
            at += long;
            Token::Name(rest[..long].to_string())
        } else if let Some((sign, means)) = SIGNS.iter().find(|(s, _)| rest.starts_with(s)) {
            at += sign.len();
            Token::Sign(means)
        } else {
            at += c.len_utf8();
            Token::Other(c)
        };
        out.push(Placed {
            token,
            from,
            to: at,
        });
    }
    out
}

/// How long the plain decimal at the start of a text is.
fn decimal(b: &[u8]) -> usize {
    let run = |mut i: usize| {
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let mut end = run(0);
    if b.get(end) == Some(&b'.') {
        end = run(end + 1);
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let digits = end + 1 + usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        if run(digits) > digits {
            end = run(digits);
        }
    }
    end
}

fn no_meaning(c: char, here: &str) -> String {
    format!(
        "\"{c}\" has no meaning in a formula, at \"{here}\"; a number with a unit is an input with a name"
    )
}

fn near(rest: &str) -> String {
    rest.chars().take(20).collect()
}

struct Reader<'a> {
    text: &'a str,
    tokens: Vec<Placed>,
    at: usize,
    depth: usize,
    steps: Vec<Step>,
    used: Vec<bool>,
    result: &'a str,
    next_id: [usize; 2],
}

/// Reads the formula and its inputs into steps.
pub(crate) fn read(formula: &Formula<'_>) -> Result<Steps, NotRead> {
    if formula.text.chars().count() > MAX_FORMULA {
        return wrong(format!("a formula is at most {MAX_FORMULA} characters"));
    }
    if !steps::is_an_id(formula.result) {
        return Err(NotRead::wrong(
            "result",
            "a result's name is a letter or _, then up to 63 letters, digits, _ . or -",
        ));
    }
    let mut given = Vec::with_capacity(formula.inputs.len());
    for (i, input) in formula.inputs.iter().enumerate() {
        let place = format!("inputs[{i}]");
        let named = |problem: String| Err(NotRead::wrong(&format!("{place}.id"), problem));
        if WORDS.contains(&input.name) || input.name.contains('-') {
            return named(format!(
                "\"{}\" cannot name an input of a formula: a \"-\" reads as a minus, and {} have meanings of their own",
                input.name,
                WORDS.join(", ")
            ));
        }
        if input.name == formula.result || given.iter().any(|s: &Step| s.id == input.name) {
            return named(format!(
                "\"{}\" is already the name of another input or of the result",
                input.name
            ));
        }
        let note = input.note.map(str::to_string);
        if note.as_deref() == Some(WRITTEN_IN_THE_FORMULA) {
            return Err(NotRead::wrong(
                &format!("{place}.note"),
                "this note is kept for the numbers written in a formula",
            ));
        }
        given.push(steps::input(
            input.name,
            &Value::from(input.value),
            input.source.clone(),
            note,
            &place,
        )?);
    }
    let mut reader = Reader {
        text: formula.text,
        tokens: tokens(formula.text),
        at: 0,
        depth: 0,
        used: vec![false; given.len()],
        steps: given,
        result: formula.result,
        next_id: [0; 2],
    };
    if reader.tokens.is_empty() {
        return wrong("the formula is empty");
    }
    let mut answer = reader.loosest()?;
    if let Some(left) = reader.tokens.get(reader.at) {
        return wrong(reader.after_a_value(left));
    }
    if let Some(at) = reader.used.iter().position(|u| !u) {
        return Err(NotRead::wrong(
            &format!("inputs[{at}]"),
            format!(
                "\"{}\" is not in the formula, so nothing rests on it: write it in, or leave it out",
                reader.steps[at].id
            ),
        ));
    }
    if let Some(unit) = formula.unit {
        let mut worker = bare("convert", vec![answer])?;
        worker.unit = Some(steps::read_unit(unit, "unit")?);
        worker.unit_text = Some(unit.to_string());
        answer = reader.step(worker)?;
    }
    if matches!(reader.steps[answer].what, What::Worked(_)) {
        reader.steps[answer].id = formula.result.to_string();
    }
    Steps::new(reader.steps, Answers::One(answer))
}

fn bare(op: &str, args: Vec<usize>) -> Result<Worker, NotRead> {
    let (op, least, most) = steps::operator(op, "formula")?;
    if !(least..=most).contains(&args.len()) {
        let want = if least == most {
            format!("{least}")
        } else {
            format!("{least} to {most}")
        };
        return wrong(format!(
            "\"{op}\" takes {want} values, and here are {}",
            args.len()
        ));
    }
    Ok(Worker {
        op,
        args,
        unit: None,
        unit_text: None,
        digits: None,
        places: None,
        mode: None,
        source: None,
    })
}

impl Reader<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at).map(|p| &p.token)
    }

    fn take(&mut self, sign: &str) -> bool {
        let here = matches!(self.peek(), Some(Token::Sign(s)) if *s == sign);
        self.at += usize::from(here);
        here
    }

    fn take_word(&mut self, word: &str) -> bool {
        let here = matches!(self.peek(), Some(Token::Name(n)) if n == word);
        self.at += usize::from(here);
        here
    }

    fn rest(&self) -> String {
        self.tokens.get(self.at).map_or_else(
            || "the end".into(),
            |p| format!("\"{}\"", near(&self.text[p.from..])),
        )
    }

    fn after_a_value(&self, left: &Placed) -> String {
        let here = near(&self.text[left.from..]);
        match &left.token {
            Token::Sign("=") => format!(
                "\"=\" at \"{here}\": give the formula alone, without a name in front, and write \"==\" to ask whether two are equal"
            ),
            Token::Sign("|" | ")" | ",") => {
                format!("\"{here}\" closes or parts something that was not opened")
            }
            Token::Other(c) => no_meaning(*c, &here),
            Token::Sign(_) => format!(
                "\"{here}\" follows a comparison or a power, which could be read two ways: put brackets"
            ),
            Token::Name(_) | Token::Number(_) => format!(
                "\"{here}\" follows a value with nothing between them: write \"*\" to multiply, and give a number that has a \
                 unit as an input with a name"
            ),
        }
    }

    fn fresh(&mut self, letter: char) -> String {
        loop {
            let n = &mut self.next_id[usize::from(letter == 's')];
            *n += 1;
            let id = format!("{letter}{n}");
            if id != self.result && !self.steps.iter().any(|s| s.id == id) {
                return id;
            }
        }
    }

    fn step(&mut self, worker: Worker) -> Result<usize, NotRead> {
        let id = self.fresh('s');
        self.push(Step {
            id,
            what: What::Worked(worker),
            note: None,
        })
    }

    fn push(&mut self, step: Step) -> Result<usize, NotRead> {
        if self.steps.len() >= MAX_STEPS {
            return wrong(format!("a calculation has at most {MAX_STEPS} steps"));
        }
        self.steps.push(step);
        Ok(self.steps.len() - 1)
    }

    fn worked(&mut self, op: &str, args: Vec<usize>) -> Result<usize, NotRead> {
        self.step(bare(op, args)?)
    }

    /// Values joined by one word or sign, taken together as one step.
    fn chain(
        &mut self,
        op: &str,
        next: fn(&mut Self) -> Result<usize, NotRead>,
        joins: impl Fn(&mut Self) -> bool,
        first: usize,
    ) -> Result<usize, NotRead> {
        let mut args = vec![first];
        while joins(self) {
            if args.len() == MAX_ARGS {
                args = vec![self.worked(op, args)?];
            }
            args.push(next(self)?);
        }
        if args.len() == 1 {
            Ok(first)
        } else {
            self.worked(op, args)
        }
    }

    fn loosest(&mut self) -> Result<usize, NotRead> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return wrong(format!("brackets go at most {MAX_DEPTH} deep"));
        }
        let first = self.xor()?;
        let out = self.chain("or", Self::xor, |r| r.take_word("or"), first)?;
        self.depth -= 1;
        Ok(out)
    }

    fn xor(&mut self) -> Result<usize, NotRead> {
        let first = self.and()?;
        self.chain("xor", Self::and, |r| r.take_word("xor"), first)
    }

    fn and(&mut self) -> Result<usize, NotRead> {
        let first = self.not()?;
        self.chain("and", Self::not, |r| r.take_word("and"), first)
    }

    fn not(&mut self) -> Result<usize, NotRead> {
        let mut turned = false;
        while self.take_word("not") {
            turned = !turned;
        }
        let said = self.comparison()?;
        if turned {
            self.worked("not", vec![said])
        } else {
            Ok(said)
        }
    }

    fn comparison(&mut self) -> Result<usize, NotRead> {
        let a = self.sum()?;
        for (sign, op) in [
            ("==", "eq"),
            ("!=", "ne"),
            ("<=", "le"),
            (">=", "ge"),
            ("<", "lt"),
            (">", "gt"),
        ] {
            if self.take(sign) {
                let b = self.sum()?;
                return self.worked(op, vec![a, b]);
            }
        }
        Ok(a)
    }

    fn sum(&mut self) -> Result<usize, NotRead> {
        let mut total = self.product()?;
        loop {
            if matches!(self.peek(), Some(Token::Sign("+"))) {
                total = self.chain("add", Self::product, |r| r.take("+"), total)?;
            } else if self.take("-") {
                let less = self.product()?;
                total = self.worked("sub", vec![total, less])?;
            } else {
                return Ok(total);
            }
        }
    }

    fn product(&mut self) -> Result<usize, NotRead> {
        let mut made = self.signed()?;
        loop {
            if matches!(self.peek(), Some(Token::Sign("*"))) {
                made = self.chain("mul", Self::signed, |r| r.take("*"), made)?;
            } else if self.take("/") {
                let by = self.signed()?;
                made = self.worked("div", vec![made, by])?;
            } else if self.take_word("mod") {
                let by = self.signed()?;
                made = self.worked("mod", vec![made, by])?;
            } else {
                return Ok(made);
            }
        }
    }

    fn signed(&mut self) -> Result<usize, NotRead> {
        let mut turned = false;
        loop {
            if self.take("-") {
                turned = !turned;
            } else if !self.take("+") {
                break;
            }
        }
        let value = self.power()?;
        if turned {
            self.worked("neg", vec![value])
        } else {
            Ok(value)
        }
    }

    fn power(&mut self) -> Result<usize, NotRead> {
        let base = self.value()?;
        if !self.take("^") {
            return Ok(base);
        }
        let turned = self.take("-");
        let mut exponent = self.value()?;
        if turned {
            exponent = self.worked("neg", vec![exponent])?;
        }
        self.worked("pow", vec![base, exponent])
    }

    fn literal(&mut self, raw: String) -> Result<usize, NotRead> {
        if let Some(at) = self.steps.iter().position(|s| s.literal() == Some(&raw)) {
            return Ok(at);
        }
        let id = self.fresh('n');
        let step = steps::input(
            &id,
            &Value::from(raw),
            None,
            Some(WRITTEN_IN_THE_FORMULA.into()),
            "formula",
        )?;
        self.push(step)
    }

    fn value(&mut self) -> Result<usize, NotRead> {
        if self.take("(") {
            let inside = self.loosest()?;
            return if self.take(")") {
                Ok(inside)
            } else {
                wrong(format!("a bracket is not closed before {}", self.rest()))
            };
        }
        if self.take("|") {
            let inside = self.loosest()?;
            if !self.take("|") {
                return wrong(format!("a \"|\" is not closed before {}", self.rest()));
            }
            return self.worked("abs", vec![inside]);
        }
        let rest = self.rest();
        match self.peek().cloned() {
            Some(Token::Number(raw)) => {
                self.at += 1;
                self.literal(raw)
            }
            Some(Token::Name(word)) if matches!(word.as_str(), "true" | "false") => {
                self.at += 1;
                self.literal(word)
            }
            Some(Token::Name(name)) if !WORDS.contains(&name.as_str()) => {
                self.at += 1;
                if self.take("(") {
                    self.call(&name)
                } else {
                    self.named(&name)
                }
            }
            Some(Token::Other(c)) => wrong(no_meaning(c, rest.trim_matches('"'))),
            _ => wrong(format!("a value was expected at {rest}")),
        }
    }

    fn named(&mut self, name: &str) -> Result<usize, NotRead> {
        let inputs = self.used.len();
        if let Some(at) = self.steps[..inputs].iter().position(|s| s.id == name) {
            self.used[at] = true;
            return Ok(at);
        }
        if steps::not_here(name) {
            return Err(NotRead::not_here(
                "formula",
                name,
                format!("{name} is not worked out here yet"),
            ));
        }
        let there: Vec<&str> = self.steps[..inputs].iter().map(|s| s.id.as_str()).collect();
        let there = if there.is_empty() {
            "none are given".into()
        } else {
            format!("given are {}", there.join(", "))
        };
        wrong(format!("\"{name}\" is the name of no input: {there}"))
    }

    fn call(&mut self, name: &str) -> Result<usize, NotRead> {
        let (op, ..) = steps::operator(name, "formula")?;
        if op == "with_unit" {
            return wrong(
                "with_unit says where its unit comes from, which a formula has no place for: give the value as an input with its unit",
            );
        }
        let takes_unit = matches!(op, "convert" | "magnitude");
        let mut args = Vec::new();
        let (mut unit, mut places, mut mode) = (None, None, None);
        while !self.take(")") {
            if !args.is_empty() && !self.take(",") {
                return wrong(format!("{name}( is not closed before {}", self.rest()));
            }
            if takes_unit && args.len() == 1 && unit.is_none() {
                unit = Some(self.unit_text(name)?);
            } else if op == "round" && self.beside("mode") {
                mode = Some(self.word_after_equals("mode")?);
            } else if matches!(op, "round" | "ceil" | "floor") && self.beside("places") {
                places = Some(self.whole_after_equals()?);
            } else {
                args.push(self.loosest()?);
            }
        }
        let mut worker = bare(op, args)?;
        if takes_unit {
            let Some(unit) = unit else {
                return wrong(format!(
                    "{name} takes a unit second, as in \"{name}(x, mm)\""
                ));
            };
            worker.unit = Some(steps::read_unit(&unit, "formula")?);
            if op == "magnitude" && unit.is_empty() {
                return wrong("magnitude takes a unit to name, and 1 is none");
            }
            worker.unit_text = Some(unit);
        }
        worker.places = places;
        worker.mode = mode
            .as_deref()
            .map(|m| steps::Mode::named(m, "formula"))
            .transpose()?;
        self.step(worker)
    }

    /// The text of a unit, up to the bracket that closes the call.
    fn unit_text(&mut self, name: &str) -> Result<String, NotRead> {
        let from = self.tokens.get(self.at).map_or(self.text.len(), |p| p.from);
        let (mut to, mut open) = (from, 0usize);
        while let Some(placed) = self.tokens.get(self.at) {
            match placed.token {
                Token::Sign("(") => open += 1,
                Token::Sign(")") if open == 0 => break,
                Token::Sign(")") => open -= 1,
                _ => {}
            }
            to = placed.to;
            self.at += 1;
        }
        let text = self.text[from..to].trim();
        if text.is_empty() {
            return wrong(format!(
                "{name} takes a unit second, as in \"{name}(x, mm)\""
            ));
        }
        // A plain number is asked for as 1.
        Ok(if text == "1" {
            String::new()
        } else {
            text.to_string()
        })
    }

    fn beside(&mut self, key: &str) -> bool {
        let next = self.tokens.get(self.at + 1).map(|p| &p.token);
        let here = matches!(self.peek(), Some(Token::Name(n)) if n == key)
            && next == Some(&Token::Sign("="));
        self.at += if here { 2 } else { 0 };
        here
    }

    fn word_after_equals(&mut self, key: &str) -> Result<String, NotRead> {
        match self.peek().cloned() {
            Some(Token::Name(word)) => {
                self.at += 1;
                Ok(word)
            }
            _ => wrong(format!("{key}= is followed by a word, not {}", self.rest())),
        }
    }

    fn whole_after_equals(&mut self) -> Result<i64, NotRead> {
        let turned = self.take("-");
        match self.peek().cloned() {
            Some(Token::Number(n)) if n.parse::<i64>().is_ok_and(|n| n <= steps::MAX_PLACES) => {
                self.at += 1;
                let n = n.parse::<i64>().unwrap_or(0);
                Ok(if turned { -n } else { n })
            }
            _ => wrong(format!(
                "places= is followed by a whole number up to {}, not {}",
                steps::MAX_PLACES,
                self.rest()
            )),
        }
    }
}
