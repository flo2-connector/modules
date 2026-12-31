# Interface 19: a calculation

It says everything that crosses the boundary of `calc`, and the rules that hold there. How `calc` keeps them is in
[detailed design 16](../detailed-design/16-calc.md).

`calc` works out a calculation exactly, with its units. It shows the formula and the working, and writes the calculation
as text that can be run again. It holds the everyday part of the calculator
[flo2-calc](https://github.com/flo2-connector/flo2-calc), in Rust. The rest of flo2-calc moves in piece by piece; until a
piece has, `calc` says that it is not here (section 6).

## 1. The sides

| Side | Who | What it does at this boundary |
|---|---|---|
| Provides | `calc` | reads a calculation, works it out, shows it, writes it as text, runs that text again |
| Uses | the program, or a module of its own | hands in a formula and its inputs, or a list of steps; keeps the text; says in its own words what a refusal means there |

`calc` uses no other module. It reads no file, no clock and no setting, keeps nothing between two calls, and does not know
what a calculation is for. Keeping the text, and linking it to whatever rests on it, is the program's own work. Any number
of threads ask it at once.

```mermaid
flowchart LR
  program["the program"] -- "a formula and its inputs, or steps" --> calc["calc"]
  program -- "a text that was kept" --> calc
  calc -- "the answer, the formula, the working, the text to keep" --> program
  calc -- "why it was not read, or not worked out" --> program
```

## 2. What a calculation is

**Steps, each with an id.** An input holds a value; a step worked out has an operator and takes other steps by their ids. One
step answers, or several. A calculation is made in one of two ways.

### From a formula

`capacity / draw`, with every name in it given as an input: its value with its unit as text (`"450 mAh"`), where the value
came from, and a note. The answer has a name, and may have a unit it is wanted in.

Loosest first: `or`; `xor`; `and`; `not`; `==` `!=` `<` `<=` `>` `>=`; `+` `-`; `*` `/` `mod`; a minus in front; `^`. There are
brackets and `|x|`, and any operator of the table below can be called by its name: `min(a, b)`, `convert(a / b, h)`,
`round(x, places=2, mode=half_up)`, `k_of_n(2; a, b, c)`. The exception is `with_unit`, since a formula has no place for its
source.

What could be read two ways is refused: `2 x`, `a^b^c`, `a < b < c`. A number written in the formula is a plain number. One
with a unit is an input with a name, so that it can say where it came from. An input the formula does not name is refused
too, since nothing would rest on it.

### From steps

JSON, in the form flo2-calc takes:

```json
{"nodes": [{"id": "capacity", "value": "450 mAh", "source": "the cell's datasheet"},
           {"id": "draw", "value": "13 mA"},
           {"id": "lasts", "op": "div", "args": ["capacity", "draw"]}],
 "result": "lasts"}
```

`result` is an id or a list of ids; left out, the last step answers. An id is a letter or `_`, then up to 63 letters, digits,
`_`, `.` or `-`. A calculation has at most 500 steps, and a step takes at most 100 values.

| Operators | |
|---|---|
| `add` `sub` `mul` `div` `neg` `abs` `min` `max` `pow` | arithmetic; `pow` takes a whole exponent |
| `convert` `magnitude` `with_unit` | with `unit`: into a unit; how many of a unit, as a plain number; a unit put on a plain number, with the `source` that states it |
| `ceil` `floor` `round` | with `places` (-1000 to 1000, 0 when left out); `round` with `mode`: `half_even` when left out, `half_away_from_zero`, `half_toward_zero`, `half_up`, `half_down` |
| `eq` `ne` `lt` `le` `gt` `ge` | give true or false |
| `and` `or` `not` `nand` `nor` `xor` `k_of_n` `count_true` `to_number` | over true and false |
| `mod` `divides` `gcd` `choose` `factorial` | over whole numbers |

### A value

A number with its unit as text: `"1.4 mm"`, `"-2.5e3"`, `"1/3"`; or true or false. A number is at most 80 characters, up to
1e1000 either way. A JSON number is taken when it is whole; any other has already lost its exact value, and is refused with
the text to write instead.

A **unit** is spelled one way (`mm`, `kg/(m*s^2)`, `Btu/h`, `USD/h`). An unknown spelling is refused, never guessed, with the
spelling meant where that is certain.

A **source** is text, or up to 8 texts by name. `calc` keeps it word for word and never reads it, so a program can put an
id of its own there. Only a rate between two currencies must have one, and `with_unit`.

## 3. What crosses

| Ask | Given | Answer |
|---|---|---|
| Read a formula | the formula, the answer's name, the unit wanted, the inputs | the calculation, or why it was not read |
| Read steps | JSON | the same |
| Read a kept text | the text | the same; a text that was changed is refused |
| Change an input | an input's id, its new value and source | the calculation with it |
| Which inputs have no source | nothing | their ids. A number written in the formula is not one of them |
| Work it out | the bounds | the answers, every value, the formula, the working; or the refusal |
| Write it as text | what working it out gave | the text to keep (section 5) |
| Run a kept text again | the text, the bounds | the same; or each place that differs, what the text says and what it gives now; or the refusal |

**A value that comes back** has its text with its unit, its exact fraction where that text is rounded, the unit it was worked
out in where it is shown in a simpler one, and the number and the unit apart. It can be asked for as a binary fraction, for a
program that keeps one.

**The formula and the working** are lines of text with LaTeX beside each: `lasts = capacity / draw = 450/13 h`. The working has
every step with its number, its formula, the values written in, and `given`, `exact` or `refused` with the kind.

## 4. Rules that hold

1. **An answer is exact, or there is none.** Every number is a fraction of two whole numbers. A value whose decimal ends
   within 40 digits is written exactly; any other is written to 30 digits, half to even, with its exact fraction beside it.
   What is worked out next takes the exact value.
2. **Values that measure different things are never combined**, and no unit is dropped. An angle is not a plain number, and
   `deg` and `rad` are not mixed. Two currencies need a rate that says where it came from.
3. **A temperature on a scale is not a change of temperature.** 20 degC plus 5 delta_degC is 25 degC; 20 degC times 2 is
   refused. A `K` known to be a change is written `delta_K`.
4. **A result is in the unit its operator gives**: the first one's for a sum, a least or a greatest. A compound is shown in a
   simpler unit where one is exactly its size (V/mA as kohm), or measures what one of its own parts does.
5. **What is shown is made from what was worked out.** A formula that is shown can be read as a formula, but for one with
   `with_unit`, and gives the same answer.
6. **The same calculation gives the same answer, the same text and the same refusal everywhere.** The bounds are counts,
   not times.
7. **The same answer as flo2-calc**: value, unit, formula, working, refused step and kind of refusal. Section 7 says how that
   is held, and where the two differ.
8. **A bound is looked at before the work is done**, so a power with a billion digits is refused without being made.

### The bounds

| Bound | Default | What it counts |
|---|---|---|
| digits | 2,000 | the digits of an exact number, above or below its fraction line |
| work | 100,000,000 | for each operation, the square of the length of its numbers in 64-bit words, added up |

With the defaults the heaviest calculations tried took half a second on one core (`the_heaviest_calculations_take_about_a_second`).

## 5. The text that is kept

One JSON object on one line, its keys in order, with no time and no place in it. Its shape is version 1:

| Key | Holds |
|---|---|
| `record_format`, `schema_version`, `status` | `calculation`, `1`, `computed` |
| `graph` | the steps, whole, as section 2 gives them. This is what is run again |
| `inputs` | for each input: `id`, `value`, `unit`, `source` (`null` for none), and `exact` where the text is rounded |
| `values` | for each step, in order: `node`, `value`, and where they apply `exact` and `simplified_from` |
| `result`, or `results` for a list | the same, for what answers |
| `formula` | each line: `node`, `text`, `latex` |
| `content_hash` | `sha256:` and the SHA-256 of the text without this key |

A program may use `content_hash` as the checksum of the calculation it keeps. It shows a text that was changed or damaged,
and is no signature: somebody who changes the text can write a new hash, and then running it again shows a result that does
not follow. The `graph` is one flo2-calc reads, and `status`, `inputs` and `result` are where its records have them. The
text as a whole is not a record of flo2-calc's and does not say it is.

A new shape gets a new version, and a version once kept can always be run again.

## 6. Failures

**Not read**: nothing was worked out. It says the place in what was given (`nodes[2].unit`, `inputs[0].value`, `formula`), what
is wrong there, and which of two it is: wrong, or **not here**, with the name of the operator, unit or kind of value that has
not moved in.

**Refused**: a step could not be worked out. It says the step, its operator, the kind, the reason, the units where they are the
reason, and gives everything worked out before it.

| Kind | When |
|---|---|
| `unit_mismatch` | values that measure different things |
| `offset_temperature` | a temperature on a scale where only a change has a meaning |
| `type_mismatch` | a number where true or false is taken, or the other way round |
| `out_of_domain` | a number the operator does not take, such as a fraction for `gcd` |
| `division_by_zero`, `undefined`, `bad_exponent` | as named; `undefined` is zero to the power zero |
| `exceeds_limits` | past a bound |
| `not_here` | the answer would be a rounded value: a power that is not whole, deg into rad |

**Not here yet**: roots, `exp`, logarithms, `pi`, trigonometry, decibels, distributions and tests, lists of numbers, primes. A
program that calls flo2-calc as a helper can send such a calculation there: the steps are the same.

## 7. What a check of this interface shows

`crates/calc/tests`:

- `a_calculation.rs`: reading a formula, both kinds of failure, the bounds, a kept text followed, changed by hand, and run
  again.
- `same_answers.rs`: every calculation flo2-calc's own tests read, and 400 made at random, against what flo2-calc 0.15.0
  answers (`answer-key/`, with the script that asks it).

The two differ here, and nowhere else that was found:

- A formula has brackets where it would read as another calculation without them: `a * (b mod c)`, and a sum added to a
  temperature. flo2-calc 0.15.0 leaves them out.
- `min` or `max` of one value is not read. flo2-calc takes one there because it may be a list.
- The parts of a source are not checked: flo2-calc gives some of them a meaning.
- A JSON whole number of more than 64 bits has to be written as text.

## 8. The names in the code

Every name `calc` makes public. A test reads this section and fails when it and the code differ, either way
(`checks/tests/public_names.rs`).

| What it belongs to | Names in `calc` |
|---|---|
| A formula and its inputs | `calc::Formula`, `calc::Input`, `calc::Source` |
| A calculation, and how it is made | `calc::Calculation`, `calc::Calculation::from_formula`, `calc::Calculation::from_steps`, `calc::Calculation::from_kept`, `calc::Calculation::with_input`, `calc::Calculation::without_source` |
| Why it was not read | `calc::NotRead`, `calc::Because` |
| Working it out, and the bounds | `calc::Calculation::work_out`, `calc::Bounds` |
| What it gave | `calc::Worked`, `calc::ShownValue`, `calc::ShownValue::exactly`, `calc::ShownValue::as_f64`, `calc::Line`, `calc::WorkedStep` |
| Why it was refused | `calc::Refused`, `calc::RefusalKind`, `calc::RefusalKind::name` |
| The text to keep, and running it again | `calc::Worked::to_keep`, `calc::run_again`, `calc::RanAgain`, `calc::Difference` |

## 9. How each function is called

A test holds these lines against the code, as above.

```text
calc::Calculation::from_formula(formula: &Formula<'_>) -> Result<Self, NotRead>
calc::Calculation::from_kept(text: &str) -> Result<Self, NotRead>
calc::Calculation::from_steps(steps: &Value) -> Result<Self, NotRead>
calc::Calculation::with_input(&self, name: &str, value: &str, source: Option<Source>) -> Result<Self, NotRead>
calc::Calculation::without_source(&self) -> Vec<&str>
calc::Calculation::work_out(&self, bounds: &Bounds) -> Result<Worked, Box<Refused>>
calc::RefusalKind::name(self) -> &'static str
calc::ShownValue::as_f64(&self) -> Option<f64>
calc::ShownValue::exactly(&self) -> &str
calc::Worked::to_keep(&self) -> String
calc::run_again(text: &str, bounds: &Bounds) -> Result<RanAgain, NotRead>
```
