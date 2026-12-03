---
name: banger-readme
description: >-
  Create, audit, and iteratively improve standout GitHub README files using rmb
  (banger-readme). Use when the user asks to create a README, improve or audit
  a README, generate an SVG logo or dark/light header banner, set up companion
  hygiene files (LICENSE, CONTRIBUTING.md, CODE_OF_CONDUCT.md, SECURITY.md), or
  gate README quality in CI. Scores against 50+ criteria across 7 categories
  and iterates until reaching an A grade (80+).
---

# Banger README (`rmb`)

Author and polish GitHub READMEs that score **A (80+)** or **A+ (90+)** on `rmb`, backed by deterministic scoring across Content Completeness, Visual Design, Project Hygiene, Cognitive Funneling, Text Quality, Image Heuristics, and Anti-Patterns.

## Modes

- **Default / Improve**: Audit the existing `README.md`, fix the highest-impact gaps, and iterate until reaching **A (80+)**.
- **Create (`--create`)**: Build a new README from scratch with SVG logo/header and companion hygiene files.
- **Logo (`--logo`)**: Generate `assets/logo.svg` and dark/light `assets/header.svg` banners matching the project's identity.
- **Score / Audit (`--score`)**: Run `rmb` scoring only and report the scorecard and prioritized recommendations.

## Tool Priority (MCP First, CLI Fallback)

1. **Prefer the bundled `rmb` MCP tools** when available:
   - `score_readme` — score a local directory, README file, or (when `rmb mcp --allow-remote` is enabled) a raw `http(s)://` URL. Includes repository hygiene & local image checks.
   - `score_draft` — score raw Markdown in memory before overwriting `README.md` (pass `repo_dir` to include local hygiene & image checks).
   - `get_rubric` — inspect live categories, check weights, anti-pattern penalties, and compiled optional features (`deep`, `links`, `multi_lang`).
2. **CLI fallback** when MCP is unavailable: run `rmb score . --json` directly, or invoke [run-rmb.sh](./scripts/run-rmb.sh) by its path relative to this installed `SKILL.md` while keeping the target repository as your working directory (e.g. `"<skill-dir>/scripts/run-rmb.sh" score . --json`). If `rmb` is not installed, tell the user to install it with `cargo install banger-readme`.
3. **Subagent audit**: For large repositories or pre/post verification without cluttering context, you may delegate a read-only audit to the bundled `readme-auditor` subagent.

## Running on Pi

When the bundled Pi extension (`plugin/extensions/banger-readme.ts`) is loaded, prefer its native tools over shelling out or writing SVGs by hand:

- **`readme_score`** — runs `rmb score --json` and returns a compact, ranked fix list.
- **`readme_ask`** — asks the companion-file and palette setup questions with options and previews.
- **`readme_svg`** — generates `assets/logo.svg` and `assets/header.svg` (plus dark-mode variants) and prints the embed snippet.

## Workflow

### Step 0 — Inspect the Repository & Baseline Score

1. Read `README.md` (if present), project manifests (`Cargo.toml`, `package.json`, `pyproject.toml`, `go.mod`, etc.), top-level directory structure, and CI workflows.
2. Check existing companion files: `LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md`.
3. If `README.md` exists, run `score_readme` (or `rmb score . --json`) to capture the baseline score and failed checks.
4. If the user only asked for a score/audit (`--score`), present the scorecard and prioritized fixes and stop here.

### Step 1 — Confirm Companion Files & Visual Palette

Before creating missing companion files or generating brand assets, ask the user for their preferences (batch these into a single `ask_question` call when available, skipping any file that already exists unless the user wants to replace it):

- **License**: `MIT (Recommended)`, `Apache 2.0`, `GPLv3`, or `Keep existing / skip`
- **Contributing guide**: `Detailed CONTRIBUTING.md (Recommended)`, `Brief README section only`, or `Skip`
- **Code of Conduct**: `Contributor Covenant v2.1 (Recommended)` or `Skip`
- **Security policy**: `Add SECURITY.md (Recommended)` or `Skip`
- **Color palette** (if generating SVG logo/header):
  - `Vibrant Tech (Recommended)` — `#2563EB`, `#06B6D4`, `#1E3A5F`, `#F0F9FF`
  - `Warm Startup` — `#F43F5E`, `#F59E0B`, `#1F2937`, `#FFF7ED`
  - `Forest Natural` — `#059669`, `#0D9488`, `#064E3B`, `#ECFDF5`
  - `Midnight Minimal` — `#475569`, `#4338CA`, `#0F172A`, `#F8FAFC`

Wait for the user's answers before generating companion files or brand SVGs.

### Step 2 — Generate SVG Logo & Dark/Light Header Banners

Skip if the repository already has satisfactory visual assets and the user did not request new ones.

Create clean, responsive SVGs in `assets/`:

1. **`assets/logo.svg`** — Clean geometric mark + project identity.
   - **Critical for `rmb` Image Heuristics**: Set `viewBox="0 0 160 160"` (must be **at least `128×128`** for HiDPI checks). Display at `height="80px"` in HTML when rendered inline.
2. **`assets/header.svg`** (and **`assets/header-dark.svg`** for true dark/light mode distinctiveness) — Wide banner at the top of the README.
   - **Critical for `rmb` Image Heuristics**: Set `viewBox="0 0 1200 300"` (width must be **at least `1200`**).
   - Reference both variants with `<picture>` (`prefers-color-scheme: dark`) or GitHub `#gh-dark-mode-only` / `#gh-light-mode-only` fragments, and make their palettes genuinely distinct so `--deep` distinctiveness checks pass.

Consult [templates.md](./references/templates.md) for ready-to-use SVG and `<picture>` snippets (on Pi, call `readme_svg` with the chosen palette and icon).

### Step 3 — Draft or Refine `README.md`

Follow the 14-section **cognitive funnel** (broad → specific → community → legal) and consult [scoring-rubric.md](./references/scoring-rubric.md) for every exact rule `rmb` evaluates:

1. **Logo / Header Banner** (within first 20 lines, with descriptive `alt` text; omit a redundant `# repo-name` H1)
2. **Badges** (2–5 per line, max 15 total: CI, version, license)
3. **One-liner** (single-line plain Markdown paragraph — not `<p>` HTML — 30–400 chars, within first 30 lines)
4. **Demo GIF / Screenshot / Output** (within first 100 lines, before API docs; ≥2 images total)
5. **Feature Highlights** (emoji bullets, before Contributing)
6. **Quick Start** (explicit heading before Installation, copy-paste fenced code blocks with language tags)
7. **Table of Contents** (anchor links matching exact headings)
8. **The "Why"** (problem & motivation)
9. **Installation** (multi-platform; use `<details>` for verbose variants; before Usage)
10. **Usage / Examples** (real workflows, syntax-highlighted blocks, markdown table for flags/options)
11. **API / CLI Reference or Documentation** (links to docs)
12. **Contributing** (link to `CONTRIBUTING.md`, mention how to run tests e.g. `cargo test` / `npm test` / `pytest`, and support channels like GitHub Discussions / Discord)
13. **License** (must be in the final 20% of headings)
14. **Acknowledgements**

**Writing & Formatting Rules (`rmb` Text Quality & Visuals):**
- Write in clear, active voice (`≤20%` passive), target Flesch-Kincaid grade **7–10**, avoid clichés, vary sentence length, and keep a welcoming tone.
- Use `##` and `###` only (no `####+`, no ALL CAPS headers), include emoji in ≥3 section headings, include at least one `<details>` block and one Markdown table, and keep ≥80% of non-code/non-URL lines ≤80 chars.
- Never include placeholders (`TODO`, `TBD`, `Coming soon`, `work in progress`).
- Use `score_draft` (with `repo_dir: "."`) to pre-check a draft before writing if doing a major rewrite.

### Step 4 — Create Requested Companion Files

Create only the files approved in Step 1 (`LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`), grounded in the repository's actual build/test commands. See [templates.md](./references/templates.md) for outlines.

### Step 5 — Score and Iterate Until A (80+)

1. Run `score_readme` (`target: "."`, `threshold: 80`) or `rmb score . --json`.
2. While `score < 80`:
   - Pick the top 3 failed checks or anti-pattern penalties by point impact.
   - Fix each gap cleanly without padding or fabricating inaccurate claims (never fake CI badges for non-existent workflows or invent nonexistent support channels — ask the user if needed).
   - Re-score and repeat.
3. Stop iterating once `score >= 80` (aim for `A+` when natural) or when remaining gaps require user assets/decisions (e.g., recording a real demo GIF).

### Step 6 — Final Verification & Summary

1. Verify every relative file link, image path, and `#anchor` link in `README.md` resolves to a real file or heading.
2. Confirm every command in Quick Start, Installation, and Testing matches the repository's real CLI/build scripts.
3. Report the before → after score, grade, top percentile, files created/updated, and any optional next steps (e.g., recording a demo GIF, configuring CI gating with `rmb score . --check --threshold 80`).
