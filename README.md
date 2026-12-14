# AEOLint

> **The all-in-one linter for SEO, AEO, and GEO. Audit your website for Google, ChatGPT, and Perplexity.**

**AEOLint** is a one-stop static checker for the modern web. It audits a site in a single pass across three lenses:

- **SEO** — the traditional technical foundation: titles, descriptions, headings, canonicals, robots, sitemaps, image alt text, OpenGraph.
- **AEO** — *Answer Engine Optimization*: making sure AI answer engines (ChatGPT, Perplexity, AI Overviews) can crawl, parse, and quote your page.
- **GEO** — *Generative Engine Optimization*: the same content, measured for how well generative engines can extract and cite it.

The premise is simple: **SEO is the foundation, AEO/GEO is the increment for the AI era.** A page that is technically broken in the SEO sense will never be quoted by an answer engine, no matter how well its prose is written. So AEOLint checks the ground floor first, then layers the AI-era rules on top.

---

## Installation

### cargo

```bash
cargo install aeolint
aeolint --version
```

### npm

```bash
npx aeolint check https://example.com
```

> **Note on the npm package:** the `aeolint` npm package is published together with the
> first GitHub release of AEOLint. The npm wrapper builds (or downloads) the Rust
> binary and exposes it as the `aeolint` command, so `npx aeolint` and
> `cargo install aeolint` behave identically. Until that first release is tagged,
> install with `cargo install aeolint` or build from source:

```bash
git clone https://github.com/aeolint/aeolint
cd aeolint
cargo build --release
./target/release/aeolint --version
```

---

## Usage

Audit a live URL:

```bash
aeolint check https://example.com
```

Audit a local static build:

```bash
aeolint check ./dist
```

Emit machine-readable JSON (for CI, or for a Claude Code Skill / MCP tool to consume):

```bash
aeolint check https://example.com --json
```

Write a starter configuration file:

```bash
aeolint init
```

### Options

| Flag | Description |
|---|---|
| `--preset <recommended\|seo\|aeo\|geo>` | Which rule set to run. Default: `recommended`. |
| `--json` | Emit a structured JSON report instead of the terminal report. |
| `--config <path>` | Use a specific `aeolint.config.json` / `aeolint.config.toml`. |
| `--fail-under <score>` | Exit with code 1 when the score drops below this value. |

### Presets

| Preset | Rules run | Use when |
|---|---|---|
| `recommended` (default) | SEO + AEO/GEO | You want the full picture. |
| `seo` | SEO only | You care about classic search rankings. |
| `aeo` | AEO/GEO only | You are optimizing specifically for AI answer engines. |
| `geo` | Alias of `aeo` | Same as `aeo`; provided for discoverability. |

### Exit codes

| Code | Meaning |
|---|---|
| `0` | No errors were found (and the score met `fail-under`, if set). |
| `1` | At least one Error-level finding, or the score was below `fail-under`. |

---

## Rules

### Module A — Technical SEO (the foundation)

| Rule ID | Severity | What it checks |
|---|---|---|
| `seo/title-missing` | Error | A `<title>` element exists. |
| `seo/title-length` | Warning | The title is 10–60 characters. |
| `seo/description-missing` | Error | A `<meta name="description">` exists. |
| `seo/description-length` | Warning | The description is 50–160 characters. |
| `seo/h1-missing` | Error | The page has an `<h1>`. |
| `seo/h1-multiple` | Warning | The page has exactly one `<h1>`. |
| `seo/heading-order` | Warning | Heading levels do not skip (no `h1` → `h3`). |
| `seo/canonical-missing` | Error | A `<link rel="canonical">` exists. |
| `seo/canonical-invalid` | Warning / Error | The canonical URL is present and absolute. |
| `seo/robots-missing` | Warning | `robots.txt` is reachable. |
| `seo/sitemap-missing` | Warning | `sitemap.xml` is reachable. |
| `seo/img-alt-missing` | Error | Every `<img>` has an `alt` attribute. |
| `seo/opengraph-missing` | Warning | `og:title`, `og:description` and `og:image` are all present. |

### Module B — AEO / GEO (the AI-era increment)

| Rule ID | Severity | What it checks |
|---|---|---|
| `aeo/ai-crawler-blocked` | Error | `robots.txt` does not block `OAI-SearchBot`, `GPTBot`, `ClaudeBot`, `PerplexityBot` or `Google-Extended`. |
| `aeo/ai-crawler-not-allowed` | Info | Those AI crawlers have an explicit `User-agent` group. |
| `aeo/ai-crawlers-robots-missing` | Warning | `robots.txt` exists at all, so crawler access can be verified. |
| `aeo/llms-txt-missing` | Warning | `/llms.txt` exists at the site root. |
| `aeo/llms-txt-empty` | Error | `/llms.txt` is not empty. |
| `aeo/llms-txt-title-missing` | Warning | `/llms.txt` has an H1 title. |
| `aeo/llms-txt-summary-missing` | Info | `/llms.txt` has a blockquote summary. |
| `aeo/llms-txt-links-missing` | Warning | `/llms.txt` links to key pages. |
| `aeo/llms-txt-link-format` | Info | Links use the `- [Title](url): description` format. |
| `aeo/jsonld-missing` | Warning | JSON-LD structured data exists. |
| `aeo/jsonld-invalid` | Error | The JSON-LD block is syntactically valid JSON. |
| `aeo/jsonld-type-suboptimal` | Info | A high-value type (`FAQPage`, `HowTo`, `Article`, `Organization`) is used. |
| `aeo/content-thin` | Warning | Enough text is server-rendered for a crawler to read (guards against client-only shells). |
| `aeo/question-headings-missing` | Info | Headings are phrased as What / How / Why questions. |
| `aeo/tldr-missing` | Info | The first paragraph leads with the conclusion. |

---

## Configuration

AEOLint looks for `aeolint.config.json` (or `aeolint.config.toml`) in the audited directory and walks up from there. A starter file is written by `aeolint init`; a full example lives in [`examples/aeolint.config.json`](./examples/aeolint.config.json).

```json
{
  "$schema": "https://aeolint.dev/schema/aeolint.config.json",
  "rules": {
    "seo": true,
    "aeo": true
  },
  "overrides": {
    "seo/img-alt-missing": {
      "severity": "warning"
    }
  },
  "ignore": [
    "node_modules/**"
  ],
  "fail_under": 70
}
```

| Key | Meaning |
|---|---|
| `rules` | Turn a whole family on or off (`seo`, `aeo`, `geo`). |
| `overrides` | Per-rule `enabled` and `severity` (`error`, `warning`, `info`). |
| `ignore` | Paths to skip. |
| `fail_under` | Minimum score before the command exits non-zero. |

---

## Scoring

Every audit produces a score from 0 to 100, plus a letter grade:

- **Errors** cost 8 points each (capped at 60)
- **Warnings** cost 3 points each (capped at 25)
- **Infos** cost 1 point each (capped at 10)

| Grade | Score |
|---|---|
| A | 90–100 |
| B | 80–89 |
| C | 70–79 |
| D | 60–69 |
| F | below 60 |

---

## JSON output

`--json` emits a stable, structured report — suitable for CI gates, for a Claude Code Skill, or for an MCP server to consume.

```json
{
  "version": "0.1.0",
  "target": "https://example.com",
  "preset": "recommended",
  "score": 72,
  "grade": "C",
  "summary": {
    "errors": 1,
    "warnings": 4,
    "infos": 2,
    "total": 7
  },
  "findings": [
    {
      "rule_id": "seo/canonical-missing",
      "rule_family": "seo",
      "severity": "error",
      "message": "The page has no <link rel=\"canonical\"> element.",
      "suggestion": "Add an absolute canonical URL pointing at this page.",
      "example": "<link rel=\"canonical\" href=\"https://example.com/page\">",
      "location": "head > link[rel=canonical]"
    }
  ]
}
```

---

## License

Licensed under either of [MIT](https://opensource.org/licenses/MIT) or
[Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0), at your option.

Repository: https://github.com/aeolint/aeolint
