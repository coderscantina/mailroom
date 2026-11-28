# M01 T1: pinned sources

Checked on 2026-11-29.

## Revisions

| Source | Result |
| --- | --- |
| Holocron | `git ls-remote git@github.com:coderscantina/holocron.git HEAD refs/heads/main` returns b606ff38... for both. Matches the pin. |
| V1Per | `git ls-remote https://github.com/coderscantina/v1per.git HEAD` works and returns 613d10f. The pin fc5aadc is not on the remote. In a local checkout of the repo, fc5aadc is one commit ahead of origin main (it records the second 26.11.12 release, `git status` says "ahead 1"). The pin is valid, but only a local copy has it until it is pushed. |
| Mailpit | `git ls-remote https://github.com/axllent/mailpit.git 'refs/tags/v1.34.0*'` returns the annotated tag object bb7d15e5 and the tag's commit 55a30179 (`^{}`). main is 1f9bc21. The manifest had main's commit, so it now pins 55a30179. |
| caniemail | `git ls-remote https://github.com/hteumeuleu/caniemail.git HEAD` returns cb8109c3, the pin. Commit date 2026-09-16. |

## caniemail data

Checked out the pinned commit in `.sources/caniemail` (blobless clone, then `git checkout`).

- The repo is a Jekyll site. `_js/api.json` is a Liquid template with `permalink: "/api/data.json"`, not built JSON. The published data.json is generated from `_features/*.md` and `_data/nicenames.yml`.
- The data Mailroom embeds: `_features/*.md`, 308 files besides `_template.md`, about 1.0 MB together. Each has YAML front matter with `title`, `description`, `category` (css 216, html 77, image 14, others 2; counted by grep, one file has a tab after the key), `keywords`, `last_test_date`, `test_url`, and a `stats` map of client, platform and version to a support code (`y`, `n`, `a` with note numbers such as `y #1`, `u`). `_data/nicenames.yml` (984 bytes) maps client slugs to labels. The stats block is a YAML flow map with unquoted hyphenated keys, so milestone 09 needs a YAML parser, or a build step that reads it with one.
- The Jekyll template for data.json also emits `notes` and `notes_by_num`, which come from the body of each feature file.

## License

- `LICENSE` is MIT, "Copyright (c) 2019 Rémi Parmentier". sha256 `03d4f044342faff19184a0db21506f70a2440d597e124f93856ab927897899ea`.
- The README's License section links the same MIT license. No separate data license file exists (`find` for license files finds only `LICENSE`).
- Verdict: embedding the data in an MIT-licensed binary is allowed. MIT requires the copyright and permission notice in all copies or substantial portions, so Mailroom ships the caniemail notice with the binary, for example in a third-party notices file shown by the app.

## Not verified

- Whether the test results behind the data (linked to Email on Acid in `test_results_url`) carry rights that the repo's MIT license does not cover. The repo states MIT for everything and says nothing else. Not a legal review.
- The upstream support-code meanings beyond what the template and samples show. Milestone 09 reads the `_features` samples to settle them.
- The Holocron check used ssh and the remote, so it confirms the pin exists there, not that the repo is reachable for others.
