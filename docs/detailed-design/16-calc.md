# Detailed design 16: `calc`

How `calc` keeps [interface 19](../interfaces/19-a-calculation.md) (a calculation). It uses no other module.

It is the everyday part of [flo2-calc](https://github.com/flo2-connector/flo2-calc) written again in Rust, from
flo2-calc 0.15.0. The rules are flo2-calc's, and where a rule comes from is in flo2-calc's sources and design.

## 1. What `calc` is for

A program that keeps a number wants to keep how it was found. With `calc` built in, the number, its formula and the text
to run it again are there from one call, with no other program running.

## 2. Its parts

| File | Holds |
|---|---|
| `lib.rs` | the public types, and working the steps out one after another |
| `number.rs` | an exact fraction: read from text, arithmetic, written as text |
| `unit.rs` | the table of units, reading and writing a unit, its size and what it measures, the unit of a product, the simpler unit, the hints |
| `temperature.rs` | the steps that take a temperature on a scale |
| `steps.rs` | the steps: read from JSON, checked, put in order, written as JSON |
| `formula.rs` | a formula as text, read into steps |
| `work.rs` | every operator, and the bounds |
| `show.rs` | a value as it is written, the formula, the working |
| `kept.rs` | the text to keep, its hash, and running it again |

`formula.rs` and `steps.rs` both end in the same list of steps, and everything after works on that list. So a formula and the
steps it stands for cannot give two answers.

## 3. How each ask is carried out

### Working out

Each step is worked out as soon as all it takes is there, the earlier in the list first. The order is found when the steps are
read, and a circle is refused there, naming it.

A quantity is a fraction and a unit. The unit is atoms of the table with whole powers, in the order they first appeared.
Whether two units measure the same is asked of their base dimensions, and the number between them is the quotient of their
sizes, which are exact fractions. A step that takes or gives `degC` or `degF` goes to `temperature.rs` before anything else.

### Writing a number

A fraction in lowest terms has a decimal that ends only when its lower part is made of 2s and 5s. That is asked of the lower
part itself, by counting its trailing zero bits and finding the power of 5 from its length, so a long fraction is not divided
to find out.

### The bounds

- **Digits**: every value is measured when it is made, and each sum and product on the way. A power, a factorial and a
  binomial are sized from below before they are made: `b^n` has at least `n * log10(2) * (bits of b - 1)` digits.
- **Work**: before each operation the square of the length of its numbers is added to a count. Bringing a fraction to lowest
  terms is what takes the time, and its time grows so.

### The text to keep

The keys are put in order here and not left to `serde_json`, whose maps keep another order when some other crate of the
program turns that on. The hash would then change with the program it is built into.

## 4. Choices

| Choice | Instead of | Why |
|---|---|---|
| C1. The answers are held to flo2-calc's by a file of its answers | porting its tests | its tests ask through its own functions; a file of questions and answers can be made again for each new piece, and made longer at will |
| C2. Bounds that count | a time limit, as flo2-calc has | the same calculation is stopped at the same place on every machine, and no clock is read |
| C3. A record format of its own | flo2-calc's | flo2-calc's record says which program made it and with which libraries, and is held to a published schema; a text made here that said the same would be false |
| C4. What is not here is told apart from what is wrong | one kind of failure | a program can send the first to a helper, and must put the second right |
| C5. A formula written as text | steps alone | a person writes and reads a formula; steps for `(a + b) / c` need names nobody wants |
| C6. `num-bigint` | a binding to GMP or FLINT | it is Rust alone, so it builds wherever the program does; everyday numbers are short |
| C7. No stand-in | one, as other modules ship | a call takes its arguments and gives its answer, with nothing to open and nothing that fails by itself: a test above it uses the real one |

## 5. Moving the next piece in

1. Add its operators to the table in `steps.rs` and take them off the list of what is not here.
2. Add them to the script `tests/answer-key/make.py`, and make the answers again with the flo2-calc of the day.
3. Say in interface 19 what is new. A rounded value needs a place in what comes back, and a new version of the kept text.
