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

Emit a Markdown brief for another agent to act on:

```bash
aeolint check https://example.com --markdown
```

Print a share link — the report itself, compressed into the URL:

```bash
aeolint check https://example.com --share
```

No server, no storage, no expiry: the link *is* the data. The same link
opens on any machine, and the report page can render it without asking
anything. Past 3000 characters the CLI says so and points at the web app,
which stores a snapshot instead.

Crawl a site and audit it as a whole — the link graph, the sitemap, and the
site-level consistency rules:

```bash
aeolint scan https://example.com
```

Write a starter configuration file:

```bash
aeolint init
```

### Options

| Flag | Description |
|---|---|
| `--preset <recommended\|seo\|aeo\|geo>` | Which rule set to run. Default: `recommended`. |
| `--json` | Emit a structured JSON report instead of the terminal report. Cannot be combined with `--markdown`. |
| `--markdown` | Emit a Markdown report brief, written for an agent to act on. Cannot be combined with `--json`. |
| `--config <path>` | Use a specific `aeolint.config.json` / `aeolint.config.toml`. |
| `--fail-under <score>` | Exit with code 1 when the score drops below this value. |
| `--share` | Print a share link with the report in it. |

`aeolint scan` adds:

| Flag | Default | Description |
|---|---|---|
| `--max-pages <N>` | 50 | How many pages to crawl at most. |
| `--concurrency <N>` | 5 | How many pages to fetch at the same time. |
| `--max-depth <N>` | 3 | How many levels to follow from the home page. |
| `--save-site <path>` | — | Write the crawled site map to this file (`site.json`). |
| `--query <text>` | — | The questions to check coverage against. Repeatable. |
| `--index-dir <path>` | — | Where to keep the lexical index. A temporary directory by default. |

#### The lexical layer — `aeolint scan --query`

With `--query`, AEOLint indexes the pages it just crawled and answers the
question directly: **which pages come back for this query, with which
keywords**.

```bash
aeolint scan https://example.com --query "how to reset the device"
```

```
Queries (12 pages indexed, 2 of 4 lexical rules fired):
  "how to reset the device"
      1. https://example.com/docs/reset  score 6.51  matched: reset, device  missing: none
      2. https://example.com/faq           score 1.90  matched: reset           missing: device
```

The index is built **once** and shared: the query results and the coverage
rules read the same index. `--index-dir` keeps it on disk so a later run can
reuse it.

#### In-site co-occurrence

The query is also expanded with the words **this site** uses around the pages
it already matched (RM3, pseudo-relevance feedback): the top pages are read
for terms that recur in them but are rare across the site, and those terms are
searched again at a lower weight. The report names them.

This is **association, not meaning** — "重置" and "恢复" are related because
this site's text puts them together. It is also **site-local**: the same
query expands differently on a different site, and a five-page site has too
little text to say anything.

The expansion moves pages in the ranking. It does **not** change the verdict:
"this page is missing *timeout*" is still judged on the words you typed.

This layer measures **lexical** reachability only — BM25 over the page text.
It does not model ranking, semantics or anything a real engine does with the
signal. It answers one question: *under plain word matching, can this site be
found for this question, and does it answer it in full?*

**It runs in the native CLI only.** The layer needs a dictionary (lindera's
CJK dictionaries), threads and mmap — none of which fit in a wasm build. The
wasm build of the engine turns it off (`--no-default-features`).

#### The dictionaries — `aeolint download`

The dictionaries are the one thing that costs money **per language**: Chinese
is 28.8 MB, Japanese 45.3 MB, Korean 81.6 MB. So which ones you install is
an explicit decision, not something the build slips in:

```bash
aeolint download --all            # every language we know
aeolint download --zh --ja --ko   # only these
```

They land in `$XDG_CACHE_HOME/aeolint/dictionaries/<lang>/` and are
memory-mapped from there at run time. Without a dictionary for a language,
the pages in that language stay out of the index — AEOLint says so rather
than reporting "no page on this site mentions it".

The download is the **source** archive (sha256 pinned), compiled locally with
the same builder lindera uses, so the result is byte-for-byte the dictionary
that would have been embedded. For a self-contained binary instead, build with
`--features embed-cjk` — at 208 MB instead of 8.6 MB.

See [issue #2](https://github.com/aeolint/aeolint/issues/2) for the size
measurements and the open questions.

### Presets

| Preset | Rules run | Use when |
|---|---|---|
| `recommended` (default) | SEO + AEO/GEO (+ site-level, under `scan`) | You want the full picture. |
| `seo` | SEO only | You care about classic search rankings. |
| `aeo` | AEO/GEO only | You are optimizing specifically for AI answer engines. |
| `geo` | Alias of `aeo` | Same as `aeo`; provided for discoverability. |

The site-level rules belong to neither `seo` nor `aeo` — they need the whole
site as input — so they run under `recommended` only.

### The share link

```text
report JSON → deflate-raw → base64url → ?r=
```

The JSON is compact and its **key order is the format** — `target`, `score`,
`grade`, `counts`, `findings`, `rulesTotal`, `rulesChecked`, `preset`. The
TypeScript CLI builds the same order, and the browser builds the same order.

The compression is **our own deterministic DEFLATE encoder**, not the
platform's: zlib's output changed between versions, and "compress it the
usual way" is not a stable contract. A share link has to be the same string
everywhere. The browser reads it back with the native
`DecompressionStream('deflate-raw')` — decoding is deterministic, so any
valid deflate stream will do.

The expected bytes live in **one** file —
[`aeolint/sdk/fixtures/share-vector.json`](https://github.com/aeolint/sdk/blob/main/fixtures/share-vector.json) —
and all three engines (this CLI, the TypeScript CLI, the web app) measure
themselves against it. Two copies of a pinned string drift silently: change
one side, the other still passes its own test, and the link stops opening.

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
| `seo/title-length` | Warning / Info | The title says what the page is about — too short is a warning, unusually long is info. Google publishes no character limit. |
| `seo/description-missing` | Error | A `<meta name="description">` exists. |
| `seo/description-length` | Warning / Info | The description summarizes the page — too short is a warning, unusually long is info. Google publishes no character limit. |
| `seo/h1-missing` | Error | The page has an `<h1>`. |
| `seo/h1-multiple` | Warning | The page has one clear main heading. Google does not penalize several, but it picks one for the title link. |
| `seo/heading-order` | Warning | Heading levels do not skip (no `h1` → `h3`) — semantics and screen readers, not ranking. |
| `seo/canonical-missing` | Error | A `<link rel="canonical">` exists. |
| `seo/canonical-invalid` | Warning / Error | The canonical URL is present and absolute. |
| `seo/robots-missing` | Warning | `robots.txt` is reachable **and** the response is not an HTML error page. |
| `seo/sitemap-missing` | Warning | `sitemap.xml` is reachable **and** the response is not an HTML error page. |
| `seo/img-alt-missing` | Error | Every `<img>` has an `alt` attribute. |
| `seo/opengraph-missing` | Warning | `og:title`, `og:description` and `og:image` are all present. |
| `seo/http-status` | Error | The final response status is 2xx — auditing a 404 audits the error page. |
| `seo/x-robots-tag` | Info | The `X-Robots-Tag` response header does not say `noindex` / `nofollow`. |
| `seo/link-canonical-conflict` | Error | The `Link: rel=canonical` header and the page's `<link rel="canonical">` name the same URL. |
| `seo/opengraph-image-svg` | Warning | `og:image` points at a raster image — sharing platforms do not render SVG. |
| `seo/opengraph-url-mismatch` | Warning | `og:url` and the canonical link point at the same URL. |
| `seo/twitter-card-missing` | Warning | The page has a `twitter:card`. |
| `seo/link-text` | Warning | Link text says where the link leads — not "click here". Lighthouse's table, plus a Chinese one of our own. |
| `seo/crawlable-anchors` | Warning | The links a crawler cannot follow: a `javascript:` URL, an empty `href`, a link that only works through a script, a `file:` URL. |
| `seo/is-crawlable` | Info | The page's own `<meta name="robots">` does not block indexing. The header half is `seo/x-robots-tag`. |
| `seo/hreflang-invalid` | Warning | The `hreflang` values are language codes (`en`, `en-US`, `x-default`) and point at absolute URLs. |
| `seo/charset-missing` | Warning | The page declares its character encoding — in the markup or in the `Content-Type` header. |
| `seo/viewport` | Warning | The page declares a viewport, and it includes `width=device-width`. |
| `seo/img-dimensions-missing` | Warning | Every `<img>` carries a `width` and a `height`, so the page does not jump while the image loads. |
| `seo/robots-blocked` | Error | `robots.txt` does not disallow this page — the failure nobody notices, because the page is simply never fetched. |

### Module B — AEO / GEO (the AI-era increment)

| Rule ID | Severity | What it checks |
|---|---|---|
| `aeo/ai-crawler-blocked` | Error / Warning | `robots.txt` does not block the AI crawlers. A **search-citation** crawler (`OAI-SearchBot`, `Claude-SearchBot`, `PerplexityBot`) being blocked is an **error** — it keeps the site out of AI answers. A **training** crawler (`GPTBot`, `ClaudeBot`, `Google-Extended`, `CCBot`, `Bytespider`) being blocked is only a **warning** — that is your choice, but make it knowingly. |
| `aeo/ai-crawler-not-allowed` | Info | Those AI crawlers have an explicit `User-agent` group. |
| `aeo/ai-crawlers-robots-missing` | Warning | `robots.txt` exists at all, so crawler access can be verified. |
| `aeo/llms-txt-missing` | Info | `/llms.txt` exists at the site root. **Informational only**: a 29-site audit found no correlation between having an `llms.txt` and being cited by AI, and Google states AI Overviews / AI Mode do not need one. |
| `aeo/llms-txt-empty` | Warning | `/llms.txt` is not empty. |
| `aeo/llms-txt-title-missing` | Info | `/llms.txt` has an H1 title. |
| `aeo/llms-txt-summary-missing` | Info | `/llms.txt` has a blockquote summary. |
| `aeo/llms-txt-links-missing` | Info | `/llms.txt` links to key pages. |
| `aeo/llms-txt-link-format` | Warning | Links use the `- [Title](url): description` format. |
| `aeo/jsonld-missing` | Warning | JSON-LD structured data exists. |
| `aeo/jsonld-invalid` | Error | The JSON-LD block is syntactically valid JSON. |
| `aeo/jsonld-type-suboptimal` | Info | A type Google still documents is used (`Article`, `Organization`, `WebSite`, `BreadcrumbList`, `Product`, ...). |
| `aeo/content-thin` | Warning | Enough text is server-rendered for a crawler to read (guards against client-only shells). |
| `aeo/question-headings-missing` | Info | Headings are phrased as What / How / Why questions. |
| `aeo/tldr-missing` | Info | The first paragraph leads with the conclusion. |
| `aeo/passage-self-contained` | Info | The answer paragraph names its subject instead of pointing back at the text above — answer engines quote the paragraph, not the page. |

### The three classes of AI crawler

The crawler rules do not treat every AI bot the same, because they are not
the same kind of visitor:

| Class | Crawlers | In the `robots.txt` rules? | What blocking them means |
|---|---|---|---|
| **Search citation** | `OAI-SearchBot`, `Claude-SearchBot`, `PerplexityBot` | yes — **Error** | The site drops out of AI answers. |
| **Training** | `GPTBot`, `ClaudeBot`, `Google-Extended`, `CCBot`, `Bytespider` | yes — **Warning** | Your choice — but make it knowingly. |
| **User-triggered** | `ChatGPT-User`, `Claude-User`, `Perplexity-User` | **no** | They fetch a page because a human asked for it, and they do **not** read `robots.txt`. Block them at the CDN / WAF instead — a `User-agent:` line for them is a no-op. |

### Site-level rules — `aeolint scan`

`aeolint check` audits **one URL at a time**. Some questions only exist at the
scale of a whole site: is any page linked to at all, how deep is it, does the
sitemap match the site. `aeolint scan` crawls the site and answers those.

```bash
aeolint scan https://example.com
aeolint scan https://example.com --save-site site.json   # keep the crawl
aeolint scan https://example.com --max-pages 100 --max-depth 4
```

The crawl reads `sitemap.xml`, follows internal links breadth-first, and writes
a **site map** (`site.json`) — one entry per page with its title, headings,
visible text, outgoing links, canonical, `noindex`, `hreflang` and redirect
hops. The site-level rules read that file; nothing else does.

The crawl stays inside the mount path. A site served at `example.com/docs/`
is audited as `example.com/docs/` — the pages of `example.com/` are a
different site, and "nothing links to it" is not a statement about this one.

| Rule ID | Severity | What it checks |
|---|---|---|
| `site/orphan-page` | Warning | No page on the site links to this one. |
| `site/unreachable-page` | Warning | It is linked to, but the pages linking to it are cut off from the home page. |
| `site/deep-page` | Info | It is more than three clicks from the home page. |
| `site/hub-page` | Info | It has the most inbound links on the site. |
| `site/sitemap-noindex` | Error | A page is listed in `sitemap.xml` but asks not to be indexed. |
| `site/sitemap-dead-url` | Error | A URL in `sitemap.xml` answers with an error status. |
| `site/sitemap-unlisted` | Info | An indexable page is not listed in `sitemap.xml`. |
| `site/soft-404` | Error | A 200 response carries a page that says the page does not exist. |
| `site/redirect-chain` | Warning | The page is reached through a chain of redirects. |
| `site/canonical-invalid-target` | Error | The canonical URL points at a page that does not exist. |
| `site/canonical-noindex-conflict` | Error | The page has both a canonical link and a `noindex`. |
| `site/hreflang-not-self-referencing` | Warning | A language version canonicalises to another language. |
| `site/duplicate-title` | Warning | Several pages share one title. |
| `site/duplicate-description` | Info | Several pages share one meta description. |
| `site/url-variant-duplicate` | Warning | One page lives at several addresses. |
| `site/robots-syntax` | Error | `robots.txt` uses a directive Google does not honour — it is dropped silently. |

**Orphan pages and click depth are about reachability, not authority.** A page
that nothing links to may never be crawled, and an answer engine cannot cite a
page it never fetched. Google reports both in Search Console, which is why
they are worth checking. Hub pages are the authority half of the same graph —
inside one site the domain authority is identical for every page, so a hub is
informational only.

These rules have their own denominator: a page audit runs 48 rules, a site scan
runs those 48 **plus** these 16. The report says both.

### Lexical rules — `aeolint scan --query`

The fourth family. These need the index, and the index needs a dictionary,
threads and mmap — so they run in the native CLI only (the wasm build turns
the feature off).

| Rule ID | Severity | What it checks |
|---|---|---|
| `lexical/query-uncovered` | Warning | Some page on the site covers the query in full. |
| `lexical/query-contested` | Warning | One page owns the query — several pages do not compete for it. |
| `lexical/query-weak-title` | Info | The matching pages claim the query's words in their title, not only in the body. |
| `lexical/query-intent-mismatch` | Warning | The page that matches the question has the shape the question asks for — steps for a how-to, a table for a comparison. |

The last one is the only place the lexical layer reaches past word matching:
it asks whether the page has the **shape** the question implies, not whether
it answers it. Everything else stays on the word level — which is also where
the boundary is: this layer does not model ranking or semantics.

### The rules are written against the official behavior, not against folklore

Two rules used to enforce limits that Google does not have. They no longer do:

- **Title and description length.** The rules used to require 10–60 and 50–160
  characters. Google's own documentation says there is **no character limit**
  for either — the title link and the snippet are truncated to fit the device
  width. So the rules now report a title or description that is **too short to
  say anything** (warning) and one that is **unusually long** (info — Google
  truncates it, and you want the distinguishing words first). A rule that
  invents a limit teaches the wrong thing, and it made us shorten our own
  pages for no reason.
- **Structured data types.** `aeo/jsonld-type-suboptimal` used to call
  `FAQPage` and `HowTo` high-value. FAQ rich results stopped appearing in
  Google Search on **May 7, 2026**, and HowTo rich results were deprecated in
  September 2023. The rule now checks for a type Google still documents
  (`Article`, `Organization`, `WebSite`, `BreadcrumbList`, `Product`, ...).
  The markup itself is still valid and still parsed — the rule never tells
  anyone to delete it. Google also states that AI Overviews and AI Mode need
  no particular schema, so structured data is a **hygiene check, not a lever**;
  what matters is that the markup matches the visible text.

The full picture — what we imitate, what we deliberately do not, and how the
model-backed layer is handled — is in the hitcheck README, under
"我们模仿搜索引擎的哪些行为".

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
  "version": "0.2.0",
  "target": "https://example.com",
  "preset": "recommended",
  "score": 72,
  "grade": "C",
  "counts": { "error": 1, "warning": 4, "info": 2 },
  "rulesTotal": 40,
  "rulesChecked": 40,
  "response": { "status": 200, "headers": {} },
  "page": { "url": "https://example.com", "status": 200, "title": "Example", "h1": ["Example"], "indexable": true, "hreflang": [], "words": 120 },
  "findings": [
    {
      "rule": "seo/canonical-missing",
      "family": "seo",
      "severity": "error",
      "message": "The page has no <link rel=\"canonical\"> element.",
      "fix": "Add an absolute canonical URL pointing at this page.",
      "example": "<link rel=\"canonical\" href=\"https://example.com/page\">",
      "location": "head > link[rel=canonical]"
    }
  ]
}
```

**这个形状与 npm CLI（`aeolint-cli`）逐字一致** —— 字段名、字段顺序、值都一样，
两个引擎对同一个输入给出同一份 JSON。接这份 JSON 的脚本不用写两套适配。

对账在共享语料里做（`aeolint/sdk/fixtures/corpus.json` 的 `expectReport`）：
两套引擎各跑同一批用例，把自己的报告与语料里的期望值逐字比。
规则 id、级别、消息、**报告形状**四层都对上了。

---

## Markdown output

`--markdown` emits a brief written for **another agent to act on**. Paste it
into an agent session and the agent has everything it needs: what is wrong,
where it is, and what the fix looks like.

```markdown
# AEOLint report — https://example.com

Score 88/100 (B) · 16 of 34 rules fired · Errors 3 · Warnings 4 · Infos 9

## Errors (3)

- **seo/description-missing** — The page has no meta description.
  - Fix: Add a <meta name="description"> that summarizes the page. When it is missing, Google takes the snippet from the page content, usually the first paragraph, which may not be the sentence you want.
  - Location: head > meta[name=description]
  - Example: <meta name="description" content="A concise summary of this page, in one or two sentences.">