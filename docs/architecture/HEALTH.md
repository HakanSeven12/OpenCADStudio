# Code health

Open CAD Studio measures its own code health on every release and on every pull request. The results are on the wiki's [Code Health](https://github.com/HakanSeven12/OpenCADStudio/wiki/Code-Health) page; each pull request's checks summary has a **Code health** section. Nothing here blocks a merge. The point is to make each pull request's effect visible, thank the ones that improve things, and give contributors small, concrete cleanups to pick up.

## Where to see it

- **Code Health wiki page**: the scorecard, the trend over recent releases, what blocks each crate planned in [`TARGET.md`](TARGET.md) (*Crate readiness*), thanks to the pull requests that improved a measure, and a list of cleanups anyone can pick up. Rebuilt on every release by `.github/workflows/wiki.yml`.
- **Your pull request**: the `health (informational)` job compares your branch with the commit it merges into and lists what got better and what got worse, with the file and line, including the tests you add. If you edit a file that no test runs yet (as of the last release), it says so: a test there counts toward the coverage goal. The lint job lists clippy and rustfmt warnings in the files you touched only, so the list is about your change, not the whole tree.

## The measures

Goals, baselines and the reason for each measure are in [`health-goals.json`](health-goals.json). Goals are milestones: each count's next milestone is half the previous one, so progress shows release by release. Changing a goal is a reviewed pull request, like changing the layer rules.

The source measures (size, robustness, process-wide state) read the root package's code: `src/` and each crate of [`TARGET.md`](TARGET.md) that exists under `crates/`, such as `crates/ocs_base`. Code that moves into one of these crates is still counted, so a move does not change a value. The other workspace crates are not counted in the source measures. Coverage reads every workspace crate (see [Coverage](#coverage)). The upward dependencies are counted in `src/`, in the `src/` of each crate of `TARGET.md`, and between the workspace crates (see [`RULES.md`](RULES.md#crates)): Cargo itself only forbids cycles.

### Structure

- **Upward dependencies**: code that uses a module in a higher layer, counted in files and in module pairs. The layers and how they are counted are in [`RULES.md`](RULES.md).
- <a id="modules-that-use-each-other"></a>**Modules that use each other**: top-level modules A and B where A uses B and B uses A (any reference, not only upward ones). Such modules can only be changed and understood together.
- <a id="size"></a>**Files over 3,000 lines** and **functions over 150 lines** (from `fn` to the closing brace, production code only). Large units are hard to review and collect merge conflicts. Generated files (an opening comment that says `Generated` or `@generated`, such as `src/locale_catalog.rs`) are left out of both size measures: their size comes from the generator. A pull request's summary counts a function against the pull request only when it crosses 150 lines. A function that was already long and grows is listed apart, under *Long functions that grew*, and does not count against it: the list shows where long functions keep growing. To stop the growth, put new behaviour in a function of its own and call it from the long one. On the wiki page, *Discuss splitting a long function* lists the long functions that changed most often in the last 28 days, because a split there saves the most merge conflicts and review time (discussion #2874). A change counts when a landing on `main` changes a line inside the function; a merged pull request counts once. The function's lines are followed back one landing at a time, so a renamed function keeps its count; a moved file starts again. **Top-level `Message` variants** counts the variants of the app's message enum (`pub enum Message`, now in `crates/ocs_ui`). A variant that holds a nested `...Msg` enum counts once.
- <a id="process-wide-state"></a>**Process-wide mutable statics** and **`thread_local!` blocks**: state held for the whole process or for one thread, in production code. A static counts when its value can change after start: `static mut`, or a type with `Atomic…`, `Mutex`, `RwLock`, `OnceLock`, `OnceCell`, `Cell`, `RefCell`, `UnsafeCell` or `Condvar` in it. A constant table (`static NAMES: &[&str]`) does not count. Each `thread_local!` block counts once; the statics inside it are not counted again. Step 3 of [`TARGET.md`](TARGET.md) moves this state into the session or the app state. The wiki page lists it by module.
- <a id="string-arms"></a>**String match arms in `src/app/commands`**: lines of production code there that start with a string pattern followed by `=>`, `|` or `if`, such as `"ZOOM" | "Z" => {` or `| "PAN" => {` (a line that continues the alternatives of the line before). A string alone on its line does not count: it can be an argument. Command dispatch reads registrations (`CommandStart`, `AppCommandStart` and the others in `src/app/commands/mod.rs`); a command name that a family matches as a string is not in the registry: the test that runs every registered name does not run it, and the command-name list knows it only through a second entry (`CommandRegistration`). The count also holds option keywords and variable names, which a family matches as strings too. Move a verb to a registration of its own when you touch its family; the count must not grow (issue #4087).

### Robustness

- <a id="robustness"></a>**unwrap/expect/panic!** in production code (comments, strings and test code are skipped). A panic closes the app; returning an error lets the user recover. Counted separately for the `io` module (`crates/ocs_io/src/io`), where file import and export run on input the app does not control.
- <a id="direct-file-reads"></a>**Direct file reads**: calls to `fs::read`, `fs::read_to_string`, `File::open`, `image::open`, `ImageReader::open` and `Mmap::map` in production code (comments, strings and test code are skipped; `std::fs::read` counts as `fs::read`). A read on the UI thread stops the window for as long as the read takes (a large file, a slow network drive), and a panic in it closes the app. Read a user's file on a worker with `background_task` (`src/app/update/file/mod.rs`) instead. The count cannot tell which thread a call runs on, so a new read is not always wrong: the pull request summary lists each new one so that the author and the reviewer decide (discussion #3426).
- <a id="file-lookups"></a>**File lookups with no server check**: calls that make the system look at a path, such as `is_file`, `exists`, `metadata`, `canonicalize`, `read_dir` and `fs::copy`, in production code. The direct file reads above are not counted again. A path that comes from a drawing, or from another file that the user did not write, can name a server (`\\server\share\a.png`). On Windows, one lookup of such a path sends the user's sign-in to that server. Call `servers::allowed` (`crates/ocs_base/src/servers.rs`) before the lookup; a function that does so is not counted. A path that the user typed or picked needs no check, so a new lookup is not always wrong: the pull request summary lists each new one so that the author and the reviewer decide. The same check applies to a direct file read.
- **unsafe without a SAFETY note**: an `unsafe` block needs a `// SAFETY:` comment on its line or directly above it; an `unsafe fn` or `unsafe impl` needs `SAFETY:` or a `# Safety` doc section directly above it (attributes in between are fine). These follow clippy's `undocumented_unsafe_blocks` and `missing_safety_doc`.

### Hygiene

- <a id="hygiene"></a>**Clippy warnings**, **compiler warnings** (`cargo clippy --workspace --all-targets`) and **files rustfmt would change** (`cargo fmt --all -- --check`). Measured on releases; pull requests see only the warnings in the files they touch.

### Tests and dependencies

- <a id="tests-and-dependencies"></a>**Test functions**: the number of `#[test]` functions in `src/`, `tests/` and the workspace crates (comments and strings are ignored). Counted on every pull request, so adding tests shows in your summary and in the release's thanks list. Also **RustSec advisories** (`cargo audit`) and **crates in the dependency tree** (`cargo metadata`), on releases.

### Coverage

- <a id="coverage"></a>**Line coverage of the core layers**: the share of production lines in layers 0 to 4 (see [`RULES.md`](RULES.md)) that the test suite runs, measured with `cargo llvm-cov` on each release. A file in a crate of `TARGET.md` counts in the layer of its module when the crate lists that module, and in the crate's layer otherwise (all of `ocs_session` is layer 2). A file in any other workspace crate counts in that crate's layer from `OTHER_CRATES` in [`scripts/arch_check.py`](../../scripts/arch_check.py): the geometry, solid, constraint and expression kernels, the plugin API, the save code, STEP export and the thumbnail reader are layer 0; the user profile, the web worker and the Windows thumbnail handler are layer 6, so they count in the whole-workspace figure only. The architecture check fails a workspace crate that has no layer, so a new crate cannot drop out of the figure unseen. The long-term target is 100%; milestones are every 5 points.
- **What counts:** production lines only. Test files and lines inside `#[cfg(test)]` / `#[cfg(all(test, ...))]` modules are left out (counting them would read about six points high), and so are generated files and the paths listed under `coverage.exclude` in [`health-goals.json`](health-goals.json), each with its reason (today: GPU rendering, which needs a graphics device). An exclusion is a folder (it ends with a slash) or one exact file, so a new file is never excluded by accident. The release measurement runs on Linux; code for other platforms is not compiled there and not counted.
- **On the wiki page:** coverage per layer, and **Add tests here**: the core files with the most lines no test runs, weighted by how often each changed in the last 28 days, plus the files no test runs at all.
- Coverage is measured on releases only, because it runs the whole test suite again. Pull requests see the test functions they add instead.

## Thanks

On each release the wiki job replays every commit merged since the previous release with the source measures (structure, robustness and test functions) and thanks each contributor whose merged work improved one: removing a panic site, or adding tests, both count. The list has one line per contributor, in alphabetical order, with the totals and the pull requests they came from; it is never a ranking, and nobody is listed for making a number worse. If the replay does not finish in its time limit, the page says the list was not computed. Hygiene and coverage are compared release to release only, because rebuilding and testing every commit would take hours.

## Changes to the measures

- **December 2026: two measures follow their code into the crates.** The `Message` enum moved to `crates/ocs_ui` and the `io` module to `crates/ocs_io`, but the two measures still read the old paths in `src/`. So the releases up to v2026.48 show no value for top-level `Message` variants, and v2026.48 shows 0 for panics in file import and export. Both measures now find their code in the crates: on 2026-12-01 they read 184 and 10. The step in the trend comes from this fix, not from a change in the code.

## Running it yourself

```
python3 scripts/health.py measure                 # source measures, a few seconds
python3 scripts/health.py measure --cargo         # plus clippy, rustfmt, tests, dependencies
python3 scripts/health.py measure --cargo --coverage   # plus core-layer line coverage (needs cargo-llvm-cov)
python3 scripts/health.py diff ../main-checkout   # what your branch changes
```

`measure` prints every finding with its file and line, so you can find the panic sites or long functions in the module you are working on.
