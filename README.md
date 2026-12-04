# Tachiko Work

**An open engine for user-owned data, formulas, and rules.**

Tachiko Work is the client-neutral semantic foundation for open, user-owned
productivity tools. Its Rust engine makes data, formulas, and rules portable
across clients and gives people and AI explicit operations to inspect and
propose changes. [Tachiko Sheet](https://github.com/nurockplayer/tachiko-sheet)
is the first major client and owns the spreadsheet interface. Practical Excel
interoperability lets users migrate progressively. See the
[mission](docs/vision/mission.md#product-adoption-and-strategic-levels) and
[Product Constitution](docs/vision/product-constitution.md).

When important work is scattered across spreadsheets and scripts, it is hard to
know what a change will break. Tachiko Work makes those relationships explicit:
change a value, inspect its effects, and validate the result. Different tools can
use the same rules instead of rebuilding them.

**Workspace version 1.0.0.** The source includes the Rust engine, CLI, and
browser-client kit. There is no GitHub Release yet. The first release and its
distribution pipeline are being prepared separately.

## See the value

In the included game-balance example, increasing a sword's damage from **36 to
45** changes its calculated DPS from **40 to 50**. Work explains the dependency,
shows both changes in a semantic diff, and rejects an attack interval of zero
rather than saving a broken result.

The example uses typed data and references, deterministic formulas,
validation, and semantic diff/merge. Game balance is the first proving ground
for capabilities shared with other clients.
Neither a hosted AI service nor a Git workflow is required to use the engine.

## Try the CLI

From a macOS/Linux shell with Rust 1.85 or newer; building also downloads the
locked dependencies. This creates a separate output and leaves the fixture alone.

```sh
git clone https://github.com/nurockplayer/tachiko-work.git
cd tachiko-work
cargo build --locked -p tachiko-cli

demo=$(mktemp -d "${TMPDIR:-/tmp}/tachiko-demo.XXXXXX")
./target/debug/tachiko set examples/game-balance/game-balance.ro \
  iron_sword.damage 45 --output "$demo/buffed.ro"
./target/debug/tachiko diff examples/game-balance/game-balance.ro "$demo/buffed.ro"
./target/debug/tachiko validate "$demo/buffed.ro"
```

Expected highlights: `damage: 36 -> 45` and `affected dps: 40 -> 50`.
[Continue the walkthrough](examples/game-balance/README.md) for explanation,
rejection, export, and optional Git/CI review.

## Find your next step

| You want to… | Start here |
| --- | --- |
| Understand the whole project or work as an AI agent | [Three-minute engineering map](ARCHITECTURE.md) |
| Find the authoritative answer to a specific question | [Documentation by task](docs/README.md) |
| Build, test, or contribute | [CONTRIBUTING](CONTRIBUTING.md); agents also read [AGENTS](AGENTS.md) |
| Integrate a browser client | [Browser-client kit](packages/browser-client/README.md) |
| See direction and active work | [Roadmap](ROADMAP.md) · [Live campaign handoff](https://github.com/nurockplayer/tachiko-work/issues/374) |

See the [roadmap](ROADMAP.md) for the 1.0 source scope and v1.1 work. The
browser-client kit has its own producer qualification and compatibility boundary.

Code is dual-licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).
See [SECURITY](SECURITY.md) for reporting vulnerabilities and
[CONTRIBUTING](CONTRIBUTING.md) for the current contribution boundary.
