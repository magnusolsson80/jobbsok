#!/usr/bin/env python3
"""Writes THIRD-PARTY-LICENSES.md: every library that goes into the program, with its version and licence.
Run from the project folder after `cargo fetch`: python3 packaging/generate-third-party.py"""
import json, subprocess, collections, pathlib

meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked"], text=True))
members = set(meta["workspace_members"])
rows = sorted(((p["name"], p["version"], p.get("license") or "(see the crate)") for p in meta["packages"] if p["id"] not in members), key=lambda r: (r[0].lower(), r[1]))
counts = collections.Counter(r[2] for r in rows)
out = ["# Third-party licences", "",
       "Jobbsök itself is licensed under the MIT licence (see `LICENSE`). The program is built from the libraries below, each under its own",
       "licence; the full licence text of each library is in its source package (crates.io) and is available on request.",
       "Two parts are worth naming:", "",
       "- **Slint** (the user-interface toolkit) is used under the Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0",
       "  (https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md). Its attribution condition is met by the",
       "  AboutSlint box in the program's About window and the \"Made with Slint\" badge in the README.",
       "- **Open Sans** (the embedded font) is licensed under the Apache License 2.0; see `crates/app/ui/fonts/`.", "",
       f"## Libraries ({len(rows)})", "", "| Library | Version | Licence |", "|---|---|---|"]
out += [f"| {n} | {v} | {l.replace('|', '/')} |" for n, v, l in rows]
out += ["", "## Licences in use", ""] + [f"- {l}: {c}" for l, c in counts.most_common()]
pathlib.Path("THIRD-PARTY-LICENSES.md").write_text("\n".join(out) + "\n", encoding="utf-8")
print(f"{len(rows)} libraries, {len(counts)} licence expressions")
