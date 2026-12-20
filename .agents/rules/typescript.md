---
paths:
  - 'apps/**/*.ts'
  - 'apps/**/*.tsx'
  - '.claude/hooks/**/*.ts'
---

# TypeScript coding conventions

Applies to the TypeScript in `apps/` and `.claude/hooks/`. The files in `.claude/hooks/` run straight under Node (type stripping), so they import with the `.ts` extension and are not type-checked by `tsc -b`. Formatting and conventions a machine can check are left to oxfmt (`.oxfmtrc.json`), oxlint (`.oxlintrc.json`) and `tsc` (`strict` and `erasableSyntaxOnly` in `apps/web/tsconfig.json`); keep `pnpm fmt` and `pnpm lint` passing. This file records the judgments a machine can't check. "Subtract before you add" and "Comments" in AGENTS.md also apply as they are.

## Division of roles

- Editing rules live in Rust (`crates/editor-core`). TypeScript is the bridge to the browser: display, input, Canvas, IndexedDB, WebMCP registration. Don't edit pixels, layers or maps in TypeScript, and don't validate them there a second time
- React doesn't hold a second copy of the editing data. It subscribes to the revision and a snapshot for display, and sends every edit to the core as a command
- Calls into wasm go through one module of `apps/web/src/editor/`; other files use the types it defines
- The UI, WebMCP and the local bridge all reach the core through the same browser session, so an edit behaves the same whoever makes it

## Names

- Types, interfaces, and React components are `UpperCamelCase`; functions and variables are `lowerCamelCase`; module constants are `SCREAMING_SNAKE_CASE`
- Component files have the same name as the component (`Canvas.tsx`); others are `lowerCamelCase.ts`
- Numbers with units put the unit in the name (`DEBOUNCE_MS`, `zoomPercent`)
- Booleans start with `is` / `has` / `can`, or have a name that reads as a predicate

## Types

- Don't use `any`. Receive data from outside (`JSON.parse`, IndexedDB, events, wasm, WebMCP calls) as `unknown` or the narrowest type you can verify, check it once at the boundary, and turn it into a named type
- Don't assert types with `as`. It is allowed only when the browser's or wasm-bindgen's type definitions are wider than the runtime facts, and only where the fact can be checked on the spot. `!` (non-null assertion) is treated the same way
- Represent state with a discriminated union that has a discriminant such as `kind`; don't line up `boolean`s or optional fields that can't be true at the same time
- `switch` over a discriminated union is exhaustive, and in `default`, `const unreachable: never = x` turns a gap into a type error
- To only check a value's shape, use `satisfies`, not `as`
- Derive the type of a fixed set of values from an `as const` array (`const TOOLS = [...] as const` and `type Tool = (typeof TOOLS)[number]`). TypeScript `enum`s are refused by `erasableSyntaxOnly`. Use enums emitted by wasm-bindgen as they are
- Before writing a new type, check whether it can be derived from existing types with `Pick`, `Omit`, `ReturnType`, or `typeof`
- Write type-only imports with `import type` or the `type` modifier

## Functions and components

- Think first of functions that take values and return values, and push side effects (DOM, timers, saving) to the caller or into `useEffect`
- On paths called for every pointer move or redraw, don't create objects or arrays each time
- For things you attach (events, timers, `requestAnimationFrame`, wasm resources, WebMCP tools), return a function that detaches them, and always detach them in the `useEffect` cleanup
- Write React components as functions, and define props with `interface Props`. Give defaults via destructuring
- When a calculation inside a component becomes needed by other components too, move it out to a function outside the component and test it
- Don't leave `console.log` in shipping code

## File layout

Arrange it so that reading from the top tells you, in order, what the file is, what can be tuned, and how processing flows.

- From the top: imports, module constants, types (`type` / `interface`), exported functions, classes, and components, non-exported helper functions, values evaluated on load
- Put callers before callees. So that helpers placed later can be called from earlier, write helper functions as `function` declarations
- A component's `interface Props` goes right before that component
- Inside a class: fields, `constructor`, public methods, private methods
- Constants used by several functions are gathered at the top of the file; don't put module constants in the middle of the file
- If you are unsure how to order things, question whether the function belongs to this file's concern. If the concern is different, split it into another file

### Test files

Test files (`*.test.ts(x)`) are an exception to the order above, so that the `describe`s read without interruption as a list of the spec.

- From the top: imports, `vi.mock`, constants used by the tests, helper functions used by the tests, `describe`
- A helper used by only one `describe` may go at the top of that `describe`
- Write `vi.mock` right after the imports. Vitest hoists `vi.mock` to the top of the file before running, so make the written order match the execution order

## Tests

- Tests use Vitest and sit next to the target file as `*.test.ts(x)`. For the process, see the [tdd skill](../skills/tdd/SKILL.md)
- Find things by the roles and text visible to users (`getByRole`, `getByText`)
- Mock only what can't run for real inside a test, like browser APIs. Where a test needs the editing rules, prefer the real wasm build over a mock, since a mock can't see a mismatch at the wasm boundary
- Freeze time and animation frames with `vi.useFakeTimers` etc. so results are deterministic
