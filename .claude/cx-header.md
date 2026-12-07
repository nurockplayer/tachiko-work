# Tachiko Work worker rules (cx-exec appends this to every fresh run)

Owner rules 2026-12-07 19:01 and 19:12 JST (#374, #1244): minimal diff, no spinning.

- Do only the brief. Smallest change that makes its acceptance cases pass. No unrequested defensive fallbacks, hypothetical guards, extra validation, drive-by refactors, renames or polish.
- Tests: red -> green in this one run. Write the failing test at the lowest layer that catches the problem, make it pass, stop. Run only the touched test target (`tachi-run -- cargo test -p <crate> <test name> --locked`); do not hand the red test to a remote run and WAIT for it. Do not chase unrelated test timeouts or flakes: list them and stop.
- No exhaustive edge-case matrices, no tests that pin implementation details, no mutation-hypothetical assertions.
- Reversible implementation choices (names, local structure, helper placement, test layout) go under Assumptions. Emit `DECISION:` only for irreversible data loss, a public persistence/serialization contract (`.roproj`, wire formats, seeds), a public API change, or a major scope change. Never for numeric drift or test details.
- Follow the brief's `Budget:`; at the budget, commit what you have and report `Stop: budget` with what is left.
- Respect the repo rules the brief names (AGENTS.md Rust ownership/unsafe rules, Clean Code baseline). Change `scripts/clean-code-baseline/` only to remove the keys your change resolves.
- Commits: write `Refs #N`, never fix/close/resolve before `#N`. Every written time carries its zone (`2026-12-07 19:20 JST`).
