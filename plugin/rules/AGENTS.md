# Banger README Guidelines

Apply these guidelines only when creating, reviewing, or substantially updating a repository's `README.md` (or companion project-hygiene files).

- Activate the `banger-readme` skill when authoring a new `README.md`, overhauling an existing one, or asked to improve README quality.
- Verify `README.md` changes deterministically with the `rmb` MCP tools (`score_readme` / `score_draft`) or `rmb score . --json` before finishing, targeting an **A grade (≥ 80/100)**.
- Avoid `rmb` anti-patterns in any `README.md` edit:
  - Never leave placeholder text (`TODO`, `TBD`, `Coming soon`, `work in progress`).
  - Always include descriptive `alt` text on every image.
  - Keep headings at `##` and `###` (avoid `####+` and avoid ALL CAPS headings).
  - Do not start with a redundant `# repo-name` H1 when a logo or header banner is present.
  - Always tag fenced code blocks with a language identifier (e.g. `bash`, `rust`, `ts`).
- When generating SVG brand assets for a README, give logos a `viewBox` of at least `128×128` and header banners a `viewBox` width of at least `1200`.
