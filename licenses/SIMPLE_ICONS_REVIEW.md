# Simple Icons redistribution review (v0.1.0 candidate)

This is an inventory of the 3,476 SVG files currently copied into `dist/assets/simple-icons/icons/` and embedded in the desktop EXE by `scripts/build-frontend.ps1`. It is not a permission grant. The local upstream metadata is preserved byte-for-byte in `SIMPLE_ICONS_METADATA.json`; the local upstream CC0 project license and disclaimer are preserved in `SIMPLE_ICONS_LICENSE.md` and `SIMPLE_ICONS_DISCLAIMER.md`. `SIMPLE_ICONS_INVENTORY.tsv` maps every SVG filename to its original title, source URL, license declaration, license URL, brand guidelines URL, and review status. The mapping was checked against all 3,476 SVGs and `brand-data.js`.

| Original metadata license type | SVG count |
| --- | ---: |
| UNSPECIFIED | 3,250 |
| Apache-2.0 | 49 |
| MIT | 30 |
| CC-BY-SA-4.0 | 29 |
| custom | 23 |
| CC-BY-4.0 | 19 |
| CC0-1.0 | 12 |
| CC-BY-SA-3.0 | 11 |
| GPL-3.0-only | 8 |
| MPL-2.0 | 7 |
| BSD-3-Clause | 5 |
| CC-BY-3.0 | 4 |
| CC-BY-NC-4.0 | 4 |
| GPL-3.0-or-later | 4 |
| CC-BY-NC-ND-4.0 | 3 |
| CC-BY-NC-SA-4.0 | 3 |
| CC-BY-SA-2.5 | 3 |
| GPL-2.0-or-later | 3 |
| CC-BY-ND-4.0 | 2 |
| AGPL-3.0-only | 1 |
| AGPL-3.0-or-later | 1 |
| CC-BY-2.5 | 1 |
| CC-BY-NC-SA-3.0 | 1 |
| CC-BY-SA-2.0 | 1 |
| GPL-2.0-only | 1 |
| Unlicense | 1 |

The upstream disclaimer expressly says its project-level CC0 license does not establish that every individual brand icon is CC0. Missing icon-level metadata is therefore unresolved, not a CC0 classification. The 23 `custom` entries require review of their linked terms. The 13 entries containing `NC` or `ND` require review of their restrictions and/or separate permission before unrestricted public redistribution. The 18 GPL/AGPL entries require license-text, source and notice review. The remaining 172 entries with explicit standard license metadata still require their applicable license texts, copyright notices, attribution and change notices to be checked and packaged as required. In particular, CC-BY and CC-BY-SA entries need attribution and license links; Apache entries need its license and applicable NOTICE material; the other SPDX types have their own terms. No icon has been removed or silently relicensed.

## Other local artwork

The six `assets/ui/*.svg` icons were confirmed by the project owner as generated for this project with Codex. A scan of these six SVGs found no external image, link, `use`, or imported resource references. The Tauri application icon is sourced from the user-supplied `logo.png`: `src-tauri/icons/icon.png` is a byte-for-byte copy, and `src-tauri/icons/icon.ico` contains resized frames of that same image. Tauri references those two icon files in `src-tauri/tauri.conf.json`. No independent third-party artwork source was found in these UI assets.

**Project owner distribution decision:** retain the full bundled local icon library and its original upstream license, complete disclaimer, metadata and inventory in the v0.1.0 release materials. The owner accepts the remaining uncertainty concerning individual icon rights. This decision does not relabel unmarked icons as CC0, waive brand rights or assert that every third-party condition has been independently verified. Rights holders can request attribution, correction or removal through the GitHub Issues link in README.md.
