# Development

## Running

- install rust: https://www.rust-lang.org/tools/install
- clone this repo
- run it: `cargo run`

There are some helper scripts for local runs, too. See:

- `./dev.sh`
- `./dev-wasm.sh`

## Creating a release

- update the `VERSION` file
  - versioning scheme is semver with leading `v`, e.g. `v0.0.1`
- run `./release.sh`

To release the web version:

- run `./release-wasm.sh`
- commit the generated code (in `github_pages/`) and push

## Architecture & product docs

- [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md): module map, frame loop, threads, time domains, scoring (with diagrams)
- [docs/PRODUCT_ASSESSMENT.md](./docs/PRODUCT_ASSESSMENT.md): pillars, current state, levers, experiments
- [docs/pitches/](./docs/pitches/): shaped proposals for what's next
- [CLAUDE.md](./CLAUDE.md): quick orientation and gotchas
