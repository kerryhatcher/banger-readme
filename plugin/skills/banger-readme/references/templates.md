# `rmb` README, SVG, and Companion File Templates

Copy-pasteable building blocks tuned to pass `rmb` checks cleanly. Replace placeholders before committing (never leave `TODO` or `TBD`).

## Dark/Light Header Banner (`<picture>`)

```html
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/header-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/header.svg">
    <img src="assets/header.svg" alt="ProjectName — short tagline" width="100%">
  </picture>
</p>
```

## Badges (3–5 per line)

```html
<p align="center">
  <a href="https://github.com/OWNER/REPO/actions"><img src="https://github.com/OWNER/REPO/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://crates.io/crates/PACKAGE"><img src="https://img.shields.io/crates/v/PACKAGE.svg?label=version" alt="Version"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License"></a>
</p>
```

## One-Liner (Plain Single-Line Markdown, 30–400 chars)

```markdown
ProjectName is a fast [tool/library] that [clear value] for [audience].
```

Note: Do not begin the line with `*` (including `**ProjectName**`), `#`, `[`, `!`, `<`, or `-`, because `rmb`'s one-liner parser skips lines starting with those characters.

## Recommended Section Order (Cognitive Funnel)

````markdown
## ✨ Features

- **⚡ Fast** — concise, measurable benefit.
- **🔒 Safe** — concrete guarantee with [docs link](docs/architecture.md).

## 🚀 Quick Start

```bash
# Install
cargo install project-name

# Run
project-name --help
```

## 📋 Table of Contents

- [Features](#-features)
- [Quick Start](#-quick-start)
- [Why ProjectName?](#-why-projectname)
- [Installation](#-installation)
- [Usage](#-usage)
- [Documentation](#-documentation)
- [Contributing](#-contributing)
- [License](#-license)
- [Acknowledgements](#-acknowledgements)

## 🎯 Why ProjectName?

Explain the concrete problem and why existing approaches fall short. Keep
sentences clear, active, and direct.

## 🛠️ Installation

<details>
<summary><b>From Source</b></summary>

```bash
git clone https://github.com/OWNER/REPO
cd REPO
cargo build --release
```

</details>

### Running Tests

```bash
cargo test
```

## 📖 Usage

| Command | Description |
|---|---|
| `project-name run` | Execute the default workflow |
| `project-name check` | Validate configuration |

## 📚 Documentation

- [Architecture](docs/architecture.md)
- [API Reference](https://docs.rs/PACKAGE)

## 💬 Getting Help

- Questions? Open a [GitHub Discussion](https://github.com/OWNER/REPO/discussions).
- Bug? File an [issue](https://github.com/OWNER/REPO/issues).

## 🤝 Contributing

We welcome contributions! See [CONTRIBUTING.md](CONTRIBUTING.md) for setup,
testing, and pull request guidelines.

## 📄 License

MIT — see [LICENSE](LICENSE) for details.

## 🙏 Acknowledgements

Credit key inspirations, research, and contributors.
````

## SVG Dimension Starters

### `assets/logo.svg` (`viewBox` MUST be `>= 128×128`)

```xml
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 160" role="img" aria-label="ProjectName logo">
  <title>ProjectName</title>
  <rect width="160" height="160" rx="28" fill="#1E3A5F"/>
  <!-- Replace with a minimal geometric emblem for the project -->
  <circle cx="80" cy="80" r="46" fill="none" stroke="#06B6D4" stroke-width="12"/>
</svg>
```

### `assets/header.svg` & `assets/header-dark.svg` (`viewBox` width MUST be `>= 1200`)

```xml
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 300" role="img" aria-label="ProjectName header banner">
  <title>ProjectName</title>
  <rect width="1200" height="300" rx="16" fill="#0F172A"/>
  <text x="80" y="145" font-family="system-ui, -apple-system, sans-serif" font-size="64" font-weight="800" fill="#F8FAFC">ProjectName</text>
  <text x="80" y="205" font-family="system-ui, -apple-system, sans-serif" font-size="26" fill="#94A3B8">Clear one-line tagline for the project</text>
</svg>
```

Give `assets/header.svg` a light background with dark text and `assets/header-dark.svg` a dark background with light text so dark/light variants are visually distinct.

## Companion File Outlines

- **`LICENSE`**: Standard SPDX text for the user's chosen license with current year and copyright holder.
- **`CONTRIBUTING.md`**: Prerequisites, clone/build/test commands (`cargo test`, `npm test`, `pytest`), formatting/linting checks, PR expectations, and a link to `CODE_OF_CONDUCT.md`.
- **`CODE_OF_CONDUCT.md`**: Contributor Covenant v2.1 with a project contact method.
- **`SECURITY.md`**: Supported versions table, private vulnerability reporting channel (e.g., GitHub Security Advisories or security email), and expected response timeline.
