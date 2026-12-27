---
paths:
  - 'crates/**/*.rs'
  - 'crates/**/Cargo.toml'
  - 'Cargo.toml'
---

# Rust coding conventions

Applies to the Rust in `crates/`. Formatting is left to rustfmt (`rustfmt.toml`), and conventions a machine can check to clippy (`[workspace.lints]` in `Cargo.toml`, exceptions for tests in `clippy.toml`); keep `pnpm fmt` and `pnpm lint` passing. This file records the judgments a machine can't check. "Subtract before you add" and "Comments" in AGENTS.md also apply as they are.

## Crates and their direction

- Dependencies point toward `editor-core`: every other crate depends on it, and it depends on none of them. `editor-files` reads and saves project files and saves sprite sheets and maps for `editor-cli` and `editor-mcp`; no other crate depends on one of its siblings. Add a crate's dependency on the core when that crate first uses it
- `editor-core` knows nothing of the DOM, OS files, the network, the MCP transport, server and SDK, or wasm-bindgen. Input and output go through adapters in the crate that needs them; the core takes and returns bytes, strings and values. `pnpm lint` builds it for `wasm32-unknown-unknown` to keep that true
- Every edit goes through the core's commands. Other crates translate their input into commands and the results back; they don't change the model themselves
- Confine `wasm_bindgen` to `editor-wasm`. Names passed to JS are lowerCamelCase via `js_name`

## Names

- Types and enum variants are `UpperCamelCase`; functions, variables, and modules are `snake_case`; constants are `SCREAMING_SNAKE_CASE` ([naming in the Rust API Guidelines](https://rust-lang.github.io/api-guidelines/naming.html))
- Constants and fields for numbers with units put the unit in the name (`duration_ms`, `MAX_IMAGE_PX`). Coordinates default to pixels from the top-left with y pointing down, and colours to palette indices. Say so in the name only when it differs
- Functions returning a boolean start with `is_` / `has_` / `can_`, or have a name that reads as a predicate (`is_locked`, `contains`)
- Use the words of `docs/data-model.md` (`Project`, `Image`, `Layer`, `Frame`, `Cel`, `Tileset`, `Tilemap`, `revision`). Don't invent abbreviations
- Test names state, as a sentence, what holds (`a_fill_stops_at_a_different_colour`)

## Types and state

- Represent state with an enum. Don't line up `bool`s that can't be true at the same time. Keep per-state data in the variant's associated values
- If the differences between kinds are only values, don't scatter `match` arms; gather them in one place, an enum method or a table (a `const` array), like the console profiles
- In a `match` whose arms behave differently, don't lump enum variants into `_ =>`. Let the compiler tell you what to fix when a variant is added. `_ => None` or `matches!` that picks out a single variant is fine
- Don't keep in a field what can be derived from other values. Derive it with a function each time
- Give small value types `#[derive(Clone, Copy, Debug, PartialEq, Eq)]` and pass them by value. Add `Default` and `Hash` when you use them
- IDs are named types (`ImageId`, `LayerId`), not bare strings or integers, so one kind of ID can't be passed for another
- Use `as` numeric conversions only where the range is obvious. Sizes, coordinates and indices from outside go through `try_from` or checked arithmetic, and width times height is checked for overflow and the size limits

## Functions and modules

- A function does one thing. When the same group of arguments starts traveling through many functions, or a `bool` argument starts switching behavior, gather them into a type or enum
- Make calculations pure functions that take `&self` or values and return values, and gather state mutation into applying a command
- Visibility only as much as needed. Don't put `pub` on things other modules or crates don't use
- Small constructor functions that can be `const fn` are made `const fn`, so tables can be written as `const`

## File layout

Arrange it so that reading from the top tells you, in order, what the file is, what can be tuned, and how processing flows.

- From the top: `use`, constants and `static`s, types and their `impl`s, functions not belonging to a type, `#[cfg(test)] mod tests`
- Put a type's definition before its `impl`, and keep a type's definitions together (`enum Foo` → `impl Foo` → `impl Trait for Foo`)
- Put the file's main type first, and the component types it uses after
- Order functions by visibility, then by call order. `pub` first, private after, and within the same visibility put callers before callees. Associated functions that don't take `self` (constructors like `new`) go at the top of the `impl`
- If you are unsure how to order things, question whether the function belongs to this file's concern. If the concern is different, split it into another module
- Constants used by several functions, and limits, are gathered at the top of the file. Constants that only mean something inside one function are written as `const` inside that function's body
- Inside `mod tests`, from the top: `use`, constants used by the tests, helper functions, `#[test]` functions

## Errors and panics

- Outside tests, don't use `unwrap` or `expect` (denied by clippy), and don't panic on outside input: project files, commands from MCP or the UI, PNGs, CLI arguments. Return the error kinds of `docs/editor-core.md` instead
- A command that fails leaves the project, the history and the revision as they were. Check everything before changing anything
- In tests, `unwrap`, `expect`, and `panic!` are fine. Give `assert!`-family calls a message saying what is being checked

## Tests

- Unit tests go in `#[cfg(test)] mod tests` at the end of the target file. Tests that drive a crate from outside go in its `tests/`. For the process, see the [tdd skill](../skills/tdd/SKILL.md)
- Don't add `pub` or arguments to app code for tests. Reach them from `mod tests` in the same module via `use super::*`
- Build up the situation inside the test (a small project, a few commands). Compare pixels against expected index arrays written out in the test
