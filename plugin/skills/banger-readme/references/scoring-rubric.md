# `rmb` Scoring Rubric Reference

Exact deterministic rules implemented in `banger-readme` (`rmb score`). Keep this open only when diagnosing specific failed checks.

## Grade Scale

| Grade | Score | Label |
|---|---|---|
| `A+` | `>= 90` | Exceptional — ranks with the best in Awesome README |
| `A` | `80–89` | Excellent — well above average |
| `B` | `70–79` | Good — solid, with room for improvement |
| `C` | `60–69` | Adequate — covers basics, misses opportunities |
| `D` | `40–59` | Underdeveloped — significant gaps |
| `F` | `0–39` | Poor — needs fundamental work |

## 1. Content Completeness (35 pts max)

| Check | Pts | Exact Detection Rule |
|---|---|---|
| Logo/Banner | 3 | Image in first 20 lines: HTML `<img>` with `height`/`width`/`logo`, or Markdown image with `logo` or `.svg` |
| Badges | 3 | `>= 2` URLs matching `img.shields.io`, `camo.githubusercontent.com`, `badge.fury.io`, or `github.com/.../actions/workflows/` |
| One-liner | 3 | Plain single-line Markdown paragraph (30–400 chars, not starting with `#`, `[`, `!`, `<`, `-`, `*`) = **1.0** confidence; HTML `<p>` = **0.7** confidence |
| Demo GIF/Screenshot | 4 | `.gif` URL, heading containing `demo`/`screenshot`/`preview`, or `>= 2` total images (`![]()` + `<img>`) |
| Feature Highlights | 3 | Heading containing `feature` |
| Quick Start | 3 | Heading containing `quick` or `getting started` (**1.0**); fenced code block in first 30 lines (**0.5**) |
| Table of Contents | 2 | Heading containing `table of contents`/`contents`/`toc`, or `>= 5` anchor links `(#...)` |
| The "Why" | 2 | Heading containing `why`/`motivation`/`background`/`philosophy`/`problem` |
| Installation | 3 | Heading containing `install`/`setup`/`build`/`download` (**0.7** if >2 URLs per 400 chars after heading) |
| Usage/Examples | 3 | Heading containing `usage`/`example`/`how to` |
| API Reference | 2 | Heading containing `api`/`reference`/`documentation`/`docs` |
| Contributing | 2 | Heading containing `contribut` |
| License | 1 | Heading containing `license`/`licence` |
| Acknowledgements | 1 | Heading containing `acknowledge`/`credit`/`thanks`/`contributor` |
| Multi-language *(bonus)* | +2 | Mentions `README-`, `中文`, or `日本語` (total category capped at 35) |
| Live demo link *(bonus)* | +1 | Mentions `live demo` or `playground` (total category capped at 35) |

## 2. Visual Design (25 pts max)

| Check | Pts | Exact Detection Rule |
|---|---|---|
| Has logo image | 3 | Same logo rule as Content Completeness |
| Badge organization | 3 | No single line has `> 5` badge URLs |
| Header hierarchy (no h4+) | 2 | Zero `####` or deeper headings (Markdown or HTML `<h4>`) |
| Emoji in headers | 2 | `>= 3` headings contain a Unicode emoji |
| Image/GIF count (`>= 2`) | 3 | Total Markdown images + HTML `<img>` tags `>= 2` |
| Collapsible sections | 2 | `>= 1` `<details>` tag |
| Code syntax highlighting | 2 | `>= 50%` of fenced code blocks specify a language identifier |
| Link density | 2 | `>= 1` Markdown link per 300 characters |
| Dark/light mode support | 2 | Contains `#gh-dark-mode-only`, `#gh-light-mode-only`, `prefers-color-scheme: dark`, or `prefers-color-scheme: light` |
| Table usage | 2 | `>= 1` Markdown table with data rows |
| Line length discipline (`<= 80`) | 2 | `>= 80%` of non-indented, non-fence, non-URL lines are `<= 80` chars |

## 3. Project Hygiene (20 pts max)

| Check | Pts | Exact Detection Rule (Local Repo) |
|---|---|---|
| `LICENSE` file | 3 | `LICENSE`, `LICENSE.md`, `LICENSE.txt`, `LICENCE`, or `LICENCE.md` exists |
| `CONTRIBUTING.md` | 3 | `CONTRIBUTING.md` or `CONTRIBUTING.rst` exists |
| `CODE_OF_CONDUCT.md` | 2 | `CODE_OF_CONDUCT.md` or `CODE-OF-CONDUCT.md` exists |
| `SECURITY.md` | 2 | `SECURITY.md` exists |
| `CHANGELOG.md` | 1 | `CHANGELOG.md` or `CHANGES.md` exists |
| CI badge present | 3 | README contains `actions/workflows`, `travis-ci`, `circleci`, or `ci` |
| Test mention | 2 | Mentions `cargo test`, `npm test`, `pytest`, `run test`, or `testing` |
| Version badge | 2 | Contains `crates.io`, `npmjs.com`, `pypi.org`, `github.com`+`/v/`, or `img.shields.io`+`version` |
| Support channels | 2 | Mentions `discord`, `slack`, `matrix`, `discussions`, or `irc` |

## 4. Cognitive Funneling (15 pts max)

| Check | Pts | Exact Detection Rule |
|---|---|---|
| One-liner before installation | 3 | First plain paragraph (>30 chars) appears in lines 0–29 |
| Demo before API docs | 3 | First image appears in lines 0–99 |
| Features before contributing | 2 | Features heading index < Contributing heading index |
| Quick start before detailed install | 3 | Quick Start heading index < Install heading index |
| Install before usage | 2 | Install heading index < Usage heading index |
| License at bottom | 2 | License heading is in the last 20% of headings (`idx >= total * 0.8`) |

## 5. Text Quality (10 pts max)

Evaluated on Markdown-stripped plain prose (skipped if `< 20` words):

| Check | Pts | Exact Detection Rule |
|---|---|---|
| Readability grade (7–10) | 4 | Average Flesch-Kincaid grade across `writing-analysis` and `textstat` in `7.0..=10.0` (0.5 confidence if engines diverge >3 grades) |
| Cliché-free copy | 2 | Zero clichés detected by `writing-analysis` |
| Active voice (`<= 20%` passive) | 2 | Passive voice percentage `<= 20%` |
| Positive/welcoming tone | 1 | Comparative sentiment `> 0.1` |
| Sentence variety | 1 | Sentence structure variety `> 0.4` |

## 6. Image Heuristics (4 pts max)

Evaluated on local image paths when `repo_dir` is available:

| Check | Pts | Exact Detection Rule |
|---|---|---|
| Logo dimensions (`>= 128×128`) | 2 | Logo file (`logo`/`icon` in filename, or first local image) has SVG `viewBox` or raster size `>= 128×128` |
| Banner width (`>= 1200px`) | 1 | Banner file (`header`/`banner`/`hero` in filename) has SVG `viewBox` width or raster width `>= 1200` |
| Image format optimized | 1 | All local images are SVG or non-BMP/TIFF rasters `<= 1 MB` |

## 7. Anti-Pattern Penalties (up to −15 pts)

| Anti-Pattern | Penalty | Trigger |
|---|---|---|
| No headers (wall of text) | −5 | Zero headings |
| Placeholder text | −3 | Matches `coming soon`, `TODO`, `TBD`, `work in progress`, `under construction` |
| Excessive length (`> 2000` lines) | −2 | More than 2000 lines |
| Badge abuse (`> 15` badges) | −2 | More than 15 badge URLs |
| No code blocks | −2 | Zero code blocks |
| Duplicate title (H1 = repo name) | −1 | First heading is an H1 with `> 3` chars |
| Missing alt text on images | −1 | Any `![]()` with empty alt text |
| All-caps headers | −1 | `> 50%` of headings are ALL CAPS |

## Optional Feature Flags

When `rmb` is built with optional Cargo features (`--features deep,links,multi-lang`):
- `--deep`: Dark/light mode image distinctiveness & placeholder image detection
- `--links`: Live HTTP status verification, redirect checks, and `#anchor` fragment validation
- `--multi-lang`: Translated README readability and heading-structure parity
