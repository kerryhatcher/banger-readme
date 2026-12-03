---
name: banger-readme
description: Create, score, review, or improve a repository README using the rmb CLI and evidence from the project. Use when asked to write or evaluate a README or use banger-readme.
---

# Banger README

Use `rmb score` as a diagnostic while making documentation useful and accurate for its readers. The score is a heuristic, not a substitute for judgment. Respect the user's requested scope: a score or review alone does not authorize edits.

## Workflow

1. Identify the target repository or README. Read its existing README, project manifests, relevant source, examples, and supporting documentation. Check existing project files and instructions. Preserve the project's voice and useful content; do not assume every project needs the same sections or visual style.
2. For an existing README, run `rmb score <target>` to establish a baseline when the CLI is available. A directory includes project hygiene checks; a file uses its parent directory. For a raw remote README URL use `rmb score <url> --no-hygiene`. A missing README cannot be scored until created.
3. For a review, explain the most consequential findings with evidence and distinguish scorer suggestions from actual problems. For an edit, prioritize a clear description, verified installation and working examples, and navigation appropriate to the project. Include features, configuration, troubleshooting, contribution or license links only when supported by evidence and relevant. Do not invent badges, screenshots, commands, benchmarks, support contacts, license terms, or features.
4. Re-score after edits and use failed checks to identify further useful improvements. An A begins at 80, but do not pad the README or create unrelated files to reach a grade. Stop when remaining changes would be misleading, outside scope, or need information. Report the score and material limitations; if scoring was unavailable, say so.
5. Verify changed relative links and paths, and run practical example commands when safe and feasible. Explain checks that could not be performed. Create visual assets or companion files only when requested or clearly within the task; never invent legal or security policy details.

## CLI reference

```sh
rmb score .                     # Human-readable local report
rmb score path/to/README.md     # Score one file and its parent directory
rmb score . --json              # Report as JSON after a status line
rmb score . --check --threshold 80  # Exit nonzero below the threshold
rmb score https://example.com/README.md --no-hygiene
```

For directory and URL targets, the CLI prints a status line before the JSON object; file targets print JSON directly. Inspect the output and remove a leading status line only when present before parsing. `--check` fails when the integer part of the score is below the threshold. Optional `--deep`, `--links`, and `--multi-lang` analysis requires the corresponding Cargo build features; the flags alone may produce no analysis in a default build. Link checks may access the network. Use them when appropriate, and verify their output is present.

If `rmb` is not on PATH, use an already-built binary when available. In a checkout of banger-readme, `cargo run -- score <target>` runs the local source; otherwise explain how to install it with `cargo install banger-readme` or use the project's documented source build. Do not silently install software or claim a score without running it. The CLI provides `score` and `install`; README authoring is this skill's workflow, not an `rmb create` command.
