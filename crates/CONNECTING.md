# Connecting a tool to Studio

Every tool takes the same path. The page names a tool and a clip or an export. Rust checks both, runs the bundled program in a new private folder, and keeps the answer with the project that asked. You add a row, two small functions and a panel. You do not write process, queue, cancel or restart code.

Working examples: **Find cuts** reads a clip and changes the timeline. **Make versions** reads an export and makes files. **Make captions** (`captions.js`, `tool_jobs/speech.rs`) has a panel of its own beside the picture, needs something that Studio does not ship, and lets the person correct the answer. Which words are the same, and whose words a caption holds, is in `caption-words.js`, away from the page and the project so that a check can try every rule.

## Before you start

1. The tool's entry in `docs/Feature-tracker.md` says it passed. If not, pick another tool.
2. It follows the contract: `tool PRESET OUTPUT_DIR --json-result`, settings as JSON on stdin with the source in `file`, one JSON answer on stdout. It only reads the source and writes only inside `OUTPUT_DIR`.
3. You know what it can get wrong. The panel has to say so.

## Steps

**1. Copy the crate** into `crates/`, whole, without `target`. Copy `media-core` again too if it changed. Record the hashes in `CONNECTED.md`.

**2. Build it** beside the app, with your own target folder:

```
cargo build --offline --locked -j 4 --manifest-path crates/media-NAME/Cargo.toml
```

For a package, build each tool crate and the app with `--release` and the same `CARGO_TARGET_DIR`. A tool crate is its own workspace, so building the app does not build it. All the exes then sit in one folder for `assemble_preview.py build --binaries`.

Studio looks in `bin` in its own folder and then beside its own exe. It never uses PATH. If the program is missing, the job says so.

**3. Add a row** to `TOOLS` in `studio-app/src/tool_jobs/tools.rs`:

- `id` is the only name the page can use.
- `takes` is `Clip` or `Export`.
- `makes_files` is true if the person keeps files from it. The program then gets a second private folder as `destination` in its settings.
- `settings` gets the page's request and returns the program's settings. Use a struct with `deny_unknown_fields`, short lists and enums. Never accept a path. `file` is added for you.
- `result` turns the answer into plain words. Pass every made file through `owned(folder, name)`. Never return a path.
- `need` estimates the bytes it will write, or `little`. A job that would not fit is refused before it starts, and the output limit grows with it.
- `limits` covers the whole process tree: memory, number of processes, output size, `reserve` (space that stays free for recording), and quiet seconds before it counts as stuck. There is no total time limit. Run a large real job and read `peak_memory` in its `record.json` before you choose. `processes` there counts every program started. The limit is how many may run at once.

Add unit tests for `settings` (a wrong value, an extra key) and `result` (a real answer, a broken one, a file name with `..`).

**4. Add the panel** in `studio-ui/tool-jobs.js`:

- `start(name, subject, {tool, media, settings})` or `start(name, subject, {tool, export, settings})` shows "Starting" at once and saves the project first if needed.
- For an export, `sheet(name, subject, title, draw)` shows starting, waiting, progress, time and Cancel. You write `draw(state, error)`: `trouble` for a failure, then the result. Keep older results in it.
- For a clip, use a bar under the picture, not a panel over it. `openBar` shows how, with marks on the clip.
- A job can belong to another Studio window that has the same project open. Its `elsewhere` is true. `sheet` and `progress` say so, and there is no Cancel for it here.
- `toolDesk.moved()` runs after Save a copy. The copy is another project, so close what still shows the first one.
- Offer it from `install()`: `clip` adds to a clip's menu and `exported` adds to a finished export. Add it to `commands` too.
- The spoken name of a button starts with the words on it.
- Give the panel a width in `tool-jobs.css`.

**5. If it changes the timeline**, change nothing until the person presses a button. Then:

- Check that the movie, the clip and the file are the ones the job read. `openBar` shows how.
- Do everything in one `ui.edit(name, fn)`, so one undo reverses it.
- Turn source seconds into frames with `frameOf`. It handles trims, speed and reverse.

**6. If it needs something Studio does not ship**, look for it before the job starts, tell the program exactly what was found, and show the missing step in the panel. See `describe` and `prepare` in `tool_jobs/speech.rs`. Do not download it. Test that a program found by its name really works: every Windows PC has a `python.exe` that only opens the Store.

**7. Ship it.** Add the exe to `TOOLS` in `scripts/assemble_preview.py`. `verify_preview_package.py` fails if you forget. Add new third-party code to `THIRD_PARTY_NOTICES.md`.

**8. Prove it.** Add the tool to `scripts/verify_tool_jobs.py`, or give it a script like `scripts/verify_captions.py`, then run:

```
cargo test --offline --locked -j 4 -p studio-app --lib -- --test-threads=1 tool_jobs
cargo test --offline --locked -j 4 -p studio-app --test ipc
cargo build --offline --locked -j 4 --bin logiccut-studio
python -B scripts/verify_preview_package.py
python -B scripts/verify_tool_jobs.py --out FOLDER
python -B scripts/verify_tool_jobs.py --out FOLDER --packaged
```

`verify_captions.py` also needs `LOGICCUT_PYTHON`, a speech model on this PC, and the stand-in engine from `cargo build --examples` in `crates/media-transcript`. `--only PART` runs one part of it.

The page is built into the exe, so rebuild after every change to `studio-ui`. Look at the screenshots in `FOLDER`.

## What you get for free

| Case | What happens |
|---|---|
| Cancel, stuck, over a limit | The whole process tree stops. Unfinished files are removed and finished ones are kept |
| The drive fills up | It is refused, or stops while there is still room for a recording |
| Studio closes or crashes | The tool stops with it. The job says it was interrupted, keeps what was finished and can run again in a new folder |
| The result cannot be saved | The page says so, Studio tries again, and the next start rebuilds it from the files |
| Another project opens | The job finishes on its own. Only the project that asked can see it. An export can only be used in its own project |
| The source changes during the job | No result |
| The same request twice | One job while the first is open. Words that were heard come back at once, unless the person asks to listen again |
| Two Studio windows on one project | Each sees the jobs of the other, also while they run, and both corrections are kept |
| Another program keeps a record closed | The page says so and looks again. For the first 30 seconds Studio does not listen a second time |
| Save a copy, or open an older version | The copy starts with the words and corrections of the first project (`copies.rs`), and then has its own. Other results stay with the first |
| Words are heard again, also from a newer export of the source | Corrections move into the new words (`carry.rs`). The panel lists the ones that fit nowhere |
| A list of files named like a movie | Refused before the tool sees it |
| A made file changed or was cut short | It is not offered for saving or playing |
| Local API, AI tools, other windows | Refused |

Jobs live in `logiccut-jobs` in Studio's private storage. One runs at a time and 10 can wait. The newest 200 of each project are kept. A job with files stays until the person removes it, and words that were heard always stay. The folder is looked at on every call, so never keep a list of jobs of your own.

## Common mistakes

- A path in a setting or a result. A program's own message goes through `explain`.
- "No problems" for something the tool did not check. List it under Not checked.
- Doubt shown only by color. Write it.
- Text that is cut without a word. Refuse what is too long, say so, and leave it on the screen.
- "Try again" for something that can never work, or a message about a change that is over.
- Going on after a read failed. If something the person has made could be missing from the result, change nothing and say what could not be read.
- A promise that nothing checks, such as “the rest stays”. Say what is true each time, and name what was taken out.
- A settings wall. Pick good defaults and put the rest under one disclosure.
