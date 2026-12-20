---
name: prove-safe
description: Finds what a change can break outside its own diff, names the one fact the change is safe because of, and proves that fact by running the real code. Use before designing a change whose request states something about existing code ("only the CLI writes files", "the UI never sends a revision"), before committing a change that crosses the wasm boundary, the project file format, the MCP or CLI contract, or the revision and history rules, and when the user asks "what could this break" or for the blast radius of a change.
---

# /prove-safe

Listing callers is not the job; grep already does that. The job is the breakage grep doesn't show, and the proof that it isn't there. Don't trust your own account of the change: find the one or two facts its safety rests on and prove them.

The scope is what the user names. Otherwise it is the change being designed, or the diff against `main` with the working tree.

## How sure a fact is

For each fact the change's safety rests on, say which step it reached:

1. You said so
2. You cited a `path:line`, or the source of the library at the version in the lockfile
3. You walked the bad case step by step and showed it can't happen
4. You ran it: a test or script that calls the real code and fails loudly if the fact is false
5. You reproduced it in the running app (the web app in the browser, the CLI on a real file, the MCP server from a client)

Below step 4 the fact is unproven, and the report says so. Don't round up.

## Steps

1. **Read the change.** The diff, the symbols added, changed and removed, and what behaves differently that the diff doesn't spell out. Before a design, the request's claims about existing code are hypotheses: check them here, and let what you find decide the design.
2. **Find the fact the change is safe because of.** One sentence, such as "the new field has a default, so every project written by the last schema version still loads". If it holds, most of the frightening cases clear at once. Spend the time here, not on a long list of maybes.
3. **Look where grep stops.** In this repository the paths a symbol search misses are:
   - **The wasm boundary**: `crates/editor-wasm` and the module of `apps/web/src/editor/` that calls it agree on names, the layout of pixel buffers passed by region, and how errors cross. The generated package is a build output: TypeScript type-checks against whatever was built last
   - **The project file**: the JSON with `schema_version` (`docs/file-format.md`), the migrations from older versions, and the projects users already hold in IndexedDB and in files. Key order and formatting are part of the contract, since they keep Git diffs and AI edits small
   - **The tool contracts**: the MCP tool names and arguments, the WebMCP registrations, and the CLI's arguments, exit codes and machine-readable output (`docs/ai-integration.md`). External agents depend on them and are not in this repository
   - **Revision and history**: a failed command changes neither the project, the history nor the revision; undo and redo raise the revision; one drag or one AI batch is one history entry
   - **Stable IDs**: tile references, cels and map cells point at IDs, so reordering or deleting breaks what refers to them without naming them
   - **Profiles**: the console profiles are a table; a change to one row changes the diagnostics of every project using it
   - **Documents**: `docs/` describes the design the code follows; a change that makes one untrue is caught only by reading it
4. **Weigh each risk.** How likely it is and what it costs if it happens. Keep the real ones; list the ones you checked and cleared apart from them. Cite a real `path:line` for each. A search that finds nothing is an answer: say what you searched. Never invent a caller, a field or an API.
5. **Prove the fact.** Write and run a test or script against the real code (`pnpm test`, `cargo test` on one test, the CLI on a file, a short Node script) and paste its output. A proof worth keeping goes in as a test, by the [tdd skill](../tdd/SKILL.md); a throwaway one goes in the scratchpad, not the repository. If it can't be proven cheaply, say it is unproven.

## Report

- **What it does**, including the part that isn't obvious from the diff
- **The fact**: the one fact the change is safe because of, the step it reached, and the proof (the command and its output), or "unproven"
- **Risks**: only real ones. For each: how it breaks, `path:line`, how likely and how bad, and how to check it
- **Cleared**: what you checked and why it is fine
- **Before committing**: the cheapest test or run that would catch the real failure, with the command
