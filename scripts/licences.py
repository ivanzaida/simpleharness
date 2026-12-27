import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "THIRD-PARTY-LICENCES.txt"
TARGET = "x86_64-pc-windows-msvc"
ICON_NOTICE = "61d4226a8b64ce8dab0d0ae0523a98604bc315bf0d4235c1605efc3543daaf49"
FONTS = {
    "inter": ("Inter", "40dfe0003dcd0bbde5a51ef5df205076e0e2921bd3ba190dae4ef783d74f919b"),
    "jetbrains-mono": ("JetBrains Mono", "30f0c136e3c88e422d0791acd97238870f9054a9729bc34cf2ff0d4ed8cac4ad"),
    "lucide": ("Lucide", "de62fff4beefba3b7f875485f08b89daca0c9d61e50e805c687dff63182002b7"),
}
TERMS = {
    "MIT": "permission is hereby granted",
    "Apache-2.0": "apache license version 2.0",
    "Unicode-3.0": "unicode license v3",
    "ISC": "permission to use, copy",
    "Zlib": "this software is provided 'as-is'",
    "BSD-2-Clause": "redistribution and use in source",
    "BSD-3-Clause": "redistribution and use in source",
    "BSL-1.0": "boost software license",
    "Unlicense": "free and unencumbered software",
    "0BSD": "permission to use, copy",
    "MIT-0": "permission is hereby granted",
}

# These published crates omit the workspace licence. Use the same text from a sibling or another copy of the standard terms.
STANDARD = {
    "clipboard-win": ("error-code", "LICENSE"),
    "harfrust": ("rustybuzz", "LICENSE"),
    "rquickjs-core": ("rquickjs", "LICENSE"),
    "rquickjs-sys": ("rquickjs", "LICENSE"),
    **{name: ("codespan-reporting", "LICENSE") for name in (
        "lyon", "lyon_algorithms", "lyon_geom", "lyon_path", "lyon_tessellation", "profiling", "spirv",
    )},
}
MIT_NOTICES = {
    "lurq": "Copyright (c) 2026 ivanzaida",
    "lurq_browser": "Copyright (c) 2026 ivanzaida",
    "lurq_browser_engine": "Copyright (c) 2026 ivanzaida",
    "webview2-com": "Copyright (c) 2021 Bill Avery",
    "webview2-com-sys": "Copyright (c) 2021 Bill Avery",
    "adobe-cmap-parser": "Author (Cargo manifest): Jeff Muizelaar",
    "pdf-extract": "Author (Cargo manifest): Jeff Muizelaar",
    "type1-encoding-parser": "Author (Cargo manifest): Jeff Muizelaar",
}
EMBEDDED = {
    "aws-lc-sys": "aws-lc/third_party/fiat/LICENSE",
    "regex-syntax": "src/unicode_tables/LICENSE-UNICODE",
    "rquickjs-sys": "quickjs/LICENSE",
    "tracing-core": "src/spin/LICENSE",
}


def cargo(*args):
    result = subprocess.run(["cargo", *args, "--locked", "--offline", "--no-default-features"],
                            cwd=ROOT, capture_output=True, encoding="utf-8")
    if result.returncode:
        sys.exit("Check Cargo.lock and fetch any missing dependencies before checking licences offline.")
    return result.stdout


def packages():
    # Metadata knows the paths, but unifies features across the workspace. Only the installer's two packages count.
    tree = cargo("tree", "--package", "simpleharness", "--package", "simpleharness-core",
                 "--target", TARGET, "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}")
    wanted = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    data = json.loads(cargo("metadata", "--filter-platform", TARGET, "--format-version", "1"))
    found = {}
    for package in data["packages"]:
        key = package["name"], "v" + package["version"]
        if key in wanted:
            if key in found:
                sys.exit(f"Check the two sources of {' '.join(key)} before generating licences.")
            found[key] = package
    if missing := wanted - found.keys():
        sys.exit(f"Cargo did not identify {' '.join(min(missing))} for the licence check.")
    return [found[key] for key in sorted(found) if found[key]["id"] not in data["workspace_members"]]


def read(path):
    return path.read_text(encoding="utf-8-sig")


def notices(package, folders):
    name = package["name"]
    folder = Path(package["manifest_path"]).parent
    licence = re.sub(r"\s*/\s*", " OR ", package["license"] or "")
    selected = licence
    if name == "self_cell" and licence == "Apache-2.0 OR GPL-2.0-only":
        selected = "Apache-2.0"
    # The reviewed expressions are conjunctions of alternatives, with parentheses only around alternatives.
    group = r"[\w.-]+(?: OR [\w.-]+)*"
    clause = rf"(?:{group}|\({group}\))"
    choices = [part.strip("()").split(" OR ") for part in selected.split(" AND ")]
    if not re.fullmatch(rf"{clause}(?: AND {clause})*", selected) or any(
        option not in TERMS for options in choices for option in options
    ):
        sys.exit(f"Review the new or unknown licence for {name} {package['version']} ({licence or 'undeclared'}) in scripts/licences.py.")
    pattern = re.compile(r"licen[cs]e|copying|copyright|notice|unlicense|authors|patents|third.party", re.I)
    files = sorted(f for f in folder.iterdir() if pattern.match(f.name) and f.is_file())
    if selected != licence:
        files = [folder / "LICENSE-APACHE"]
    texts = [read(f) for f in files]
    if not files and name in STANDARD:
        other, file = STANDARD[name]
        texts.append(read(folders[other] / file))
    if not files and name in MIT_NOTICES and licence == "MIT":
        terms = read(ROOT / "LICENSE").split("\n\n", 2)[2]
        texts.append("MIT License\n\n" + MIT_NOTICES[name] + "\n\n" + terms)
    # Some packages have a COPYRIGHT or COPYING file that only points at the actual terms.
    terms = " ".join(" ".join(texts).lower().split())
    for options in choices:
        chosen = next((option for option in options if TERMS[option] in terms), None)
        if not chosen:
            sys.exit(f"Supply the missing licence text for {name} {package['version']} ({' OR '.join(options)}) in scripts/licences.py.")
        if len(choices) == 1 and (selected != licence or not files and len(options) > 1):
            licence += f" ({chosen} chosen)"
    if name in EMBEDDED:
        texts.append(read(folder / EMBEDDED[name]))
    if name == "webview2-com-sys":
        loader = folder / "x64/WebView2LoaderStatic.lib"
        if hashlib.sha256(loader.read_bytes()).hexdigest() != LOADER_HASH:
            sys.exit("Review the licence of the new WebView2 loader in scripts/licences.py.")
        texts.append(LOADER_NOTICE)
    if name == "libsqlite3-sys":
        with (folder / "sqlite3/sqlite3.c").open(encoding="utf-8") as source:
            blessing = re.search(r"The author disclaims copyright.*?you give\.", source.read(4096), re.S)
        if not blessing:
            sys.exit("Review the new SQLite notice in scripts/licences.py.")
        texts.append("SQLite\n\n" + blessing[0].replace("\n**", "\n"))
    return licence, texts


def generate():
    crates = packages()
    folders = {p["name"]: Path(p["manifest_path"]).parent for p in crates}
    index = ["Third-party licences for simpleharness on Windows x64",
             "Generated by python scripts/licences.py from the locked release dependencies.",
             "Numbers in brackets refer to the full texts below. Identical texts appear once.", ""]
    numbers = {}

    def add(label, texts):
        refs = []
        for text in texts:
            clean = "\n".join(line.rstrip() for line in text.strip().splitlines())
            if not clean:
                sys.exit(f"An empty notice was found for {label}.")
            refs.append(f"[{numbers.setdefault(clean, len(numbers) + 1)}]")
        index.append(f"{label}  {' '.join(refs)}")

    fonts = ROOT / "crates/ui/fonts"
    if {p.name for p in fonts.iterdir() if p.is_dir()} != FONTS.keys():
        sys.exit("Review the changed set of fonts and symbols in scripts/licences.py.")
    for folder, (name, expected) in FONTS.items():
        text = read(fonts / folder / "LICENSE.txt")
        if hashlib.sha256(text.encode()).hexdigest() != expected:
            sys.exit(f"Review the changed licence of {name} in scripts/licences.py.")
        add(name, [text])
    icons = read(ROOT / "crates/ui/logos/LICENSE.txt")
    if hashlib.sha256(icons.encode()).hexdigest() != ICON_NOTICE:
        sys.exit("Review the changed icon notice in scripts/licences.py.")
    add("Agent icons in this source build (trademark permissions pending)", [icons])
    index.extend(["", "Crates and their bundled notices", ""])
    for package in crates:
        licence, texts = notices(package, folders)
        add(f"{package['name']} {package['version']}  {licence}", texts)
    body = "".join(f"\n\n[{number}]\n\n{text}\n" for text, number in numbers.items())
    return "\n".join(index) + body


def run(check):
    try:
        expected = generate().encode("utf-8")
        if check:
            if not OUTPUT.is_file() or OUTPUT.read_bytes() != expected:
                sys.exit(f"{OUTPUT.name} is out of date (run python scripts/licences.py to regenerate it).")
        else:
            OUTPUT.write_bytes(expected)
    except (OSError, UnicodeError, KeyError) as error:
        sys.exit(f"Cannot collect third-party licences ({error}).")


# webview2-com-sys links this SDK library statically on MSVC but omits LICENSE.txt and NOTICE.txt from the NuGet package.
LOADER_HASH = "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8"
LOADER_NOTICE = """Microsoft.Web.WebView2 1.0.3800.47 (WebView2LoaderStatic.lib)
https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47

Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

NOTICES AND INFORMATION
Do Not Translate or Localize

This software incorporates material from third parties. Microsoft makes certain
open source code available at https://3rdpartysource.microsoft.com, or you may
send a check or money order for US $5.00, including the product name, the open
source component name, and version number, to:

Source Code Compliance Team
Microsoft Corporation
One Microsoft Way
Redmond, WA 98052
USA

Notwithstanding any other terms, you may reverse engineer this software to the
extent required to debug changes to any libraries licensed under the GNU Lesser
General Public License.

----------------------------------------------------------------

Antlr3.Runtime 3.5.2-rc1 - BSD 3-Clause

[The "BSD license"]
Copyright (c) 2011 The ANTLR Project
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

 1. Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.
 2. Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.
 3. Neither the name of the copyright holder nor the names of its
    contributors may be used to endorse or promote products derived from
    this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE AUTHOR ``AS IS'' AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED.
IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT
NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF
THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

---------------------------------------------------------

---------------------------------------------------------

StringTemplate4 4.0.9-rc1 - BSD 3-Clause

[The "BSD license"]
Copyright (c) 2011 The ANTLR Project
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

 1. Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.
 2. Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in the
    documentation and/or other materials provided with the distribution.
 3. Neither the name of the copyright holder nor the names of its
    contributors may be used to endorse or promote products derived from
    this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE AUTHOR ``AS IS'' AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED.
IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT
NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF
THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

---------------------------------------------------------"""


if __name__ == "__main__":
    run(check=False)
