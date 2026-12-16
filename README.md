# Aftershift

[![Tests](https://github.com/sklzygit/aftershift/actions/workflows/test.yml/badge.svg)](https://github.com/sklzygit/aftershift/actions/workflows/test.yml)

**Will the next version of your desktop app still find its users' files?**

Aftershift is a command-line test runner and GitHub Action for Tauri 2 and Electron. It compares default storage paths and runs your migration code on
disposable test data. Catch settings left under an old identifier, files lost
during a move, or a second launch that overwrites the first migration.

## Install

Download the [Windows x64 release](https://github.com/sklzygit/aftershift/releases/tag/v3.0.0)
or install from source with stable Rust and Git.

```sh
cargo install --locked --git https://github.com/sklzygit/aftershift --tag v3.0.0
```

## Reproduce a bug that only happens after a crash

A notes app changes its name. Its updater copies preferences first and
notes second. The broken code skips migration if preferences already exist.
An uninterrupted upgrade works. If the process stops between writes, the
next launch silently loses access to the notes.

Try the bundled [Electron example](examples/electron/migrate.mjs) from
the repo root with Node.js and Aftershift installed. In the extracted
Windows ZIP use `./aftershift.exe` in place of `aftershift`.

```sh
aftershift check --framework electron --from file:examples/electron/old.json --to file:examples/electron/new.json --scenario examples/electron --platform windows --interrupt preferences -- node examples/electron/migrate.mjs --broken
```

Expect one failure and exit code 1. The normal run and the restart use
separate copies of the same synthetic profile.

```text
PASS windows pass 1 | data/notes.txt | verified
PASS windows interrupt | preferences | adapter stopped
FAIL windows recover preferences / pass 1 | data/notes.txt | missing or inaccessible destination
```

Remove **--broken** to copy each missing file independently. Try both
checkpoints and a second launch on every layout. Expect 60 checks to pass.

```sh
aftershift check --framework electron --from file:examples/electron/old.json --to file:examples/electron/new.json --scenario examples/electron --repeat --interrupt preferences --interrupt notes -- node examples/electron/migrate.mjs
```

### Electron profiles

Run `aftershift check --framework electron --from previous` in your app.
The default config is package.json. Supply the packaged manifest if your
build changes it. The [Electron default userData directory](https://www.electronjs.org/docs/latest/api/app#appgetpathname)
uses productName, falling back to name, under AppData/Roaming on Windows,
Library/Application Support on macOS, or .config on Linux. This models
the default profile only. Custom runtime names, app.setPath, redirected
homes and non-default XDG locations require separate tests. Put Electron
fixtures and targets under **data/**. Use AFTERSHIFT_OLD_DATA and
AFTERSHIFT_NEW_DATA for the corresponding userData directories.
The example uses Node to test file migration without launching Electron.

### Interruption protocol for both frameworks

1. Run a trusted adapter directly. Do not use a launcher that spawns a
   separate migration process. Aftershift stops only its direct child.
2. At a named point between writes, compare AFTERSHIFT_INTERRUPT with
   the checkpoint name. When they match, create the file specified by
   AFTERSHIFT_READY, close it and block until killed. See the
   [Rust example](examples/rename/main.rs) for the settings checkpoint.
3. Aftershift runs the normal scenario first. For each --interrupt NAME it
   seeds a fresh profile, terminates the waiting process and starts the
   adapter again on that partial profile without the two checkpoint
   variables. The restart is pass 1. Add --repeat for pass 2.
4. A missed checkpoint, early exit or timeout fails the check. This
   tests process interruption at instrumented points. It cannot simulate
   power loss, disk corruption or an OS installer crash.

GitHub Action inputs for this demo, from a checkout containing the example:

```yaml
- uses: sklzygit/aftershift@v3
  with:
    framework: electron
    from: file:examples/electron/old.json
    to: file:examples/electron/new.json
    scenario: examples/electron
    interrupt: preferences, notes
    repeat: 'true'
    adapter: '["node","examples/electron/migrate.mjs"]'
```

## GitHub Actions

Copy [examples/upgrade.yml](examples/upgrade.yml) to
`.github/workflows/upgrade.yml` in your desktop app. The template defaults to Tauri. Set framework to electron for Electron projects. The workflow checks pull
requests, version tags and manual runs. It saves the JSON report even when
a storage check fails. To block publication, put your publish step **after**
the check in the same job, or set `needs: upgrade` on your release job in
the same workflow. An independent workflow cannot prevent another one
from publishing.

The smallest setup inside a job is:

```yaml
steps:
  - uses: actions/checkout@v4
    with:
      fetch-depth: 0
      persist-credentials: false
  - uses: sklzygit/aftershift@v3
    with:
      config: src-tauri/tauri.conf.json
```

The Action runs on Node 24 and builds the locked CLI with stable Rust on
the runner. Use a GitHub-hosted desktop runner or provide Git, Cargo and
a compatible Actions runner yourself. Only read access to contents is
needed. The Action writes a job summary and up to ten error annotations.
It does not post PR comments or publish your app.

### How the baseline is selected

On a pull request the default is the PR base commit. Other events use
`previous`, the highest numeric stable version tag reachable from the
target commit's parents. This excludes all tags on the target commit
and ignores prereleases. Accepted names are vX.Y.Z and X.Y.Z. For
WORKTREE and file inputs, Git HEAD is the reference point. This means
uncommitted edits on a tagged HEAD compare with the release before HEAD.
Set an explicit baseline to compare against HEAD itself. Shallow history
or no qualifying tag fails the automatic check. Fetch all history or
provide a baseline for a first release.

### Verify a migration in CI

Build your adapter first. Replace the example executable and scenario
with your app's paths. Arguments are a JSON array passed without a shell.

```yaml
- uses: sklzygit/aftershift@v3
  id: storage
  with:
    from: previous
    scenario: tests/profile-v1
    adapter: '["target/debug/migrate-profile", "--test-mode"]'
    repeat: 'true'
    timeout: '60'
```

Inputs match the CLI flags below. The optional **to** input defaults to
WORKTREE. The Action exposes **baseline**, **total**, **failed** and
**report** (an absolute runner-local JSON path). For example, use
`${{ steps.storage.outputs.report }}` with actions/upload-artifact.
Configuration and build errors can stop the check before a report exists.
Use trusted adapters only, especially when checking changes from forks.
Never run unreviewed migration code with release credentials.

## Compare two releases

Run from your app's repository root. Fetch both tags first.

```sh
aftershift check --from previous
aftershift check --from v1.4.0 --to v3.0.0
aftershift check --from HEAD --config desktop/tauri.conf.json --json
```

Without a scenario this checks **paths only**. A changed path fails until you
supply a fixture test. Unchanged paths say nothing about file contents.
Git revisions are read without switching branches. The default destination
is WORKTREE (your current file, including uncommitted changes). The default
Tauri config is src-tauri/tauri.conf.json. Use file:PATH on either side for direct
JSON input, including configs stored at different paths.

## Run the included regression test

From a checkout of this repository, first reproduce a broken upgrade.
The included configs change the notes app's identifier. The old profile has
dark mode enabled and one saved note.

```sh
cargo run -- check --from file:examples/rename/old.json --to file:examples/rename/new.json --scenario examples/rename
```

Expect exit 1 and six failures (two files on three layouts).
Now compile the [example adapter](examples/rename/main.rs) and verify both
the upgrade and the next launch.

```sh
cargo build --example rename
cargo run -- check --from file:examples/rename/old.json --to file:examples/rename/new.json --scenario examples/rename --repeat -- target/debug/examples/rename
```

```text
PASS linux   pass 1 | migration | completed
PASS linux   pass 1 | config/prefs.json -> config/settings.json | verified
PASS linux   pass 1 | data/notes.txt | verified
...
18 checks, 0 failed
```

## Test your own app

1. Create a scenario directory. Put small synthetic files in
   `files/config/`, `files/data/`, `files/local/`, `files/cache/` or
   `files/logs/`. Nested folders work. Every seeded file is checked.
2. By default, the new file must have the same relative path and exact bytes.
   Use an optional `checks.json` beside `files/` for moves and JSON changes.
3. Write a small executable that calls your real startup migration with the
   paths below. Pass the executable and its arguments after `--`. Build it
   yourself from the release you want to test. Git refs choose configs only.
4. Run on every release. Use `--repeat` to check expectations after a second
   successful startup on the same data.

Example [checks.json](examples/rename/checks.json) for an intentional rename
and schema change:

```json
{
  "config/prefs.json": {
    "target": "config/settings.json",
    "json": { "/theme": "dark", "/schema": 2 }
  }
}
```

Keys refer to original files. A nonempty **json** map replaces byte equality
with exact comparisons at JSON Pointers. Other fields can change. An empty
pointer selects the whole JSON value. Missing keys fail even when the expected
value is null. Use forward slashes. Unknown files, misspelled options, links
and conflicting destinations are errors. The runner loads fixture files into
memory. Avoid large production snapshots.

### Adapter contract

The program runs for each selected layout in your current working directory.
It receives these environment variables, plus the parent's environment.

| Variable | Meaning |
| --- | --- |
| AFTERSHIFT_FRAMEWORK | tauri or electron |
| AFTERSHIFT_HOME | Fresh temporary directory for this layout |
| AFTERSHIFT_PLATFORM | windows, macos or linux |
| AFTERSHIFT_PASS | 1 or 2 |
| AFTERSHIFT_OLD_ID, AFTERSHIFT_NEW_ID | Bundle identifiers or Electron profile names |
| AFTERSHIFT_OLD_CONFIG, AFTERSHIFT_NEW_CONFIG | Absolute fixture config directories |
| AFTERSHIFT_OLD_DATA, AFTERSHIFT_NEW_DATA | Absolute fixture data directories |
| AFTERSHIFT_OLD_LOCAL, AFTERSHIFT_NEW_LOCAL | Local data directories |
| AFTERSHIFT_OLD_CACHE, AFTERSHIFT_NEW_CACHE | Cache directories |
| AFTERSHIFT_OLD_LOGS, AFTERSHIFT_NEW_LOGS | Log directories |

Create destination directories as needed. Some paths are identical. Return
zero on success. Write diagnostics to stderr because adapter stdout is discarded.
The default timeout is 30 seconds per invocation. Override with `--timeout 60`.
Run synchronously without background processes. The timeout stops the direct
child only. A failed pass stops that layout and the others still run.

**Run trusted adapters only.** Aftershift copies fixtures to temporary storage
and cleans up after each layout. It does not sandbox the adapter or redirect
the OS profile. Always inject the paths above into your migration code.
Launching an ordinary app that resolves its own profile may modify real data.

### Scope and CI

| Exit | Meaning |
| --- | --- |
| 0 | All selected checks passed |
| 1 | Path change, migration error, timeout or assertion failure |
| 2 | Invalid invocation, input or fixture setup |

Use `--json` for a report with framework, interrupt, baseline, target, from, to, mode, failed and checks. Input errors
go to stderr. In CI fetch the baseline tag and use a trusted adapter.

Aftershift models standard desktop paths from Tauri 2.13. Config and data
share a root on Windows and macOS. Linux separates them. Use
`--platform windows`, `--platform macos` or `--platform linux` for one layout.
These are path simulations on the host filesystem. Run native CI for actual
platform behavior. Only the supplied JSON is read. Provide merged configs
yourself if using platform overrides. Custom appDirectoriesOverride layouts,
mobile apps, live installer execution, database schema inspection and power-loss
simulation are outside v3. An adapter can make application-specific checks
and return nonzero if they fail.

## Development

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
node --test tests/action.test.cjs
```

MIT licensed.
