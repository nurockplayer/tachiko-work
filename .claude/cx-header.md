# Tachiko Work worker rules (cx-exec appends this to every fresh run)

Owner rules 2026-12-07 19:01 and 19:12 JST (#374, #1244): minimal diff, no spinning.

- Do only the brief. Smallest change that makes its acceptance cases pass. No unrequested defensive fallbacks, hypothetical guards, extra validation, drive-by refactors, renames or polish.
- Tests: red -> green on the touched test target only (`tachi-run -- cargo test -p <crate> <test name> --locked`). Write the failing test at the lowest layer that catches the problem, make it pass with the minimal change, stop. If that local command may exceed 3 minutes (e.g. a cold build), use the cx-exec `job-run` WAIT as usual and continue red -> green when resumed; what is forbidden is splitting red and green across separate remote-test relays or waiting on CI. Do not chase unrelated test timeouts or flakes: list them and stop.
- No exhaustive edge-case matrices, no tests that pin implementation details, no mutation-hypothetical assertions.
- This rule narrows the general cx-exec DECISION instruction (Owner 2026-12-07): reversible choices inside the brief's scope, including small behaviour or numeric details the brief leaves open (names, local structure, helper placement, test layout, preview formatting), go under Assumptions and the run continues. Emit `DECISION:` only for irreversible data loss, a public persistence/serialization contract (`.roproj`, wire formats, seeds), a public API change, or a major scope change. Never for numeric drift or test details.
- Follow the brief's `Budget:`; at the budget, commit what you have and report `Stop: budget` with what is left.
- Respect the repo rules the brief names (AGENTS.md Rust ownership/unsafe rules, Clean Code baseline). Change `scripts/clean-code-baseline/` only to remove the keys your change resolves.
- Commits: write `Refs #N`, never fix/close/resolve before `#N`. Every written time carries its zone (`2026-12-07 19:20 JST`).
