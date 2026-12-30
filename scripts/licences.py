import hashlib
import itertools
import json
import re
import subprocess
import sys
import textwrap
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
    "MIT": ("permission is hereby granted", "deal in the software without restriction",
            "copyright notice and this permission notice", "dealings in the software"),
    "Apache-2.0": ("grant of copyright license", "grant of patent license", "redistribution",
                   "limitation of liability", "accepting warranty or additional liability", "end of terms and conditions"),
    "Unicode-3.0": ("unicode license v3", "permission is hereby granted", "data files or software",
                    "without prior written authorization of the copyright holder"),
    "ISC": ("permission to use copy", "permission notice appear in all copies", "use or performance of this software"),
    "Zlib": ("permission is granted to anyone", "altered source versions", "may not be removed or altered"),
    "BSD-2-Clause": ("redistribution and use in source", "redistributions in binary form", "possibility of such damage"),
    "BSD-3-Clause": ("redistribution and use in source", "redistributions in binary form",
                     "endorse or promote products", "possibility of such damage"),
    "BSL-1.0": ("boost software license", "prepare derivative works", "machine executable object code", "dealings in the software"),
    "Unlicense": ("free and unencumbered software", "public domain", "dealings in the software"),
    "CDLA-Permissive-2.0": ("community data license agreement", "may use modify and share the data",
                            "makes available the text of this agreement", "no warranty limitation of liability"),
    "0BSD": ("permission to use copy", "with or without fee", "use or performance of this software"),
    "MIT-0": ("permission is hereby granted", "deal in the software without restriction", "dealings in the software"),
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
# Its `LICENSE` only points at these, and asks for both.
IN_FOLDER = {
    "saphyr-parser": (".licenses/ChenYuheng-MIT", ".licenses/Ethiraric-MIT"),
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
# A change in these comment spans needs review before we publish the new text.
INLINE = {
    "aws-lc-sys": [
        ("aws-lc/third_party/jitterentropy/jitterentropy-library/src/jitterentropy-internal.h", 1, 40, "bfea97738104d02ba8a97ff8bf19e319a09991f1950d3072b6b7d10a5c71a57a"),
    ],
    "color_quant": [
        ("src/lib.rs", 1, 51, "0cc1bbf481666f8feab968ae5f2f55615df54aace26508337409e2e409e8a64a"),
    ],
    "cursor-icon": [
        ("src/lib.rs", 34, 102, "853a625f3e4cd57f28108930df2700efb74fa82081d2d691f5ac00e8bb445cf4"),
    ],
    "futures-channel": [
        ("src/mpsc/queue.rs", 1, 26, "9aa540d518486b915a8d422db43288c62ccb11758672d7e97de4b619d3237917"),
    ],
    "icu_provider": [
        ("src/marker.rs", 251, 262, "ad209a1e60971c3c56ec7da1addf5bad6aa7685cc4c606dd36e9b30060fefbad"),
    ],
    "image": [
        ("src/codecs/jpeg/transform.rs", 1, 52, "bef8f808cf8583849854000167ff203e47e2e6373478881a48cd7f54fbc9fc7e"),
    ],
    "libm": [
        ("src/math/acos.rs", 2, 11, "74344ebf347f27ca446e00f1c1921f705546f4b20e0fb31c183cd2c8464b1bc5"),
        ("src/math/cbrt.rs", 2, 5, "225167f203ade8fe5b0714aed4abf358d23fb9dd385a63580ba216ac88a7b799"),
        ("src/math/exp.rs", 2, 10, "15e78071c8347a689c48ec92bbdd5eba7bd8dc74f86ee3e7ad31d34b24fefe83"),
        ("src/math/exp2.rs", 3, 25, "305884b824cd53e0f1e4d1d01917dfba803679c13a9d72fbac4ab3cec3897c74"),
        ("src/math/k_tan.rs", 3, 9, "10dd2d1fe444fdcf32c50450d0f0a25537341e77972ed982625763a3ad227909"),
    ],
    "pulldown-cmark": [
        ("src/linklabel.rs", 1, 19, "7ed8ae97f296c9d4a5948f0de8ff307645a922c704f7556ea537308df209bc5f"),
        ("src/parse.rs", 1, 19, "ac38e7f89efb9318e51ac9f8c3fb428af112d7331f94859d047d6f6b8bcdca4a"),
    ],
    "rquickjs-sys": [
        ("quickjs/libunicode-table.h", 4, 44, "d28ff605271a0675a2b12d9ff65d6bd5651d0cee111b57ec2781ca353d87dae7"),
        ("quickjs/quickjs-c-atomics.h", 1, 23, "ee00f8c2e1735954ff78fa9a299984c95b527a8a3559f5b0200d8206b9fdbe04"),
    ],
    "rustls-webpki": [
        ("src/crl/mod.rs", 1, 13, "7341e27dcff580913fa9a1a82ccf0c8f0d5d740336904df8a5e16a1e0727f2c3"),
        ("src/end_entity.rs", 1, 13, "378d89b452b54a7e6a7471685b149fadb6b53c695f9f99b6268f2b444cbfd5b2"),
        ("src/subject_name/dns_name.rs", 1, 13, "2974baa9093d2510bdcfbee1e38a719796ce1387b5e6bff8a9c526ae86d53938"),
        ("src/subject_name/mod.rs", 1, 13, "9698b908a59aeaa69315449e459289c2cdb677f1418f179f9388300ceb46419c"),
        ("src/time.rs", 1, 13, "a1fff344297822d3e229f6943007694a29e6bede5b83349cb7c39117f4302e3c"),
    ],
    "schemars": [
        ("src/_private/regex_syntax.rs", 3, 30, "42cca38f4a2545be4d9aa07eda3c389814a7550793b69cc19599b4526923af85"),
    ],
    "untrusted": [
        ("src/input.rs", 1, 13, "378d89b452b54a7e6a7471685b149fadb6b53c695f9f99b6268f2b444cbfd5b2"),
    ],
    "winit": [
        ("src/keyboard.rs", 3, 70, "f3a88477725ebf227d167c58e3d02b32d250e71e9f864680e71afcd3c82639ba"),
    ],
}


def cargo(*args):
    result = subprocess.run(["cargo", *args, "--locked", "--offline", "--no-default-features"],
                            cwd=ROOT, capture_output=True, encoding="utf-8")
    if result.returncode:
        sys.exit("Run `cargo fetch --locked` before checking licences offline, and check Cargo.lock if that fails.")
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


def inline_notices(name, folder):
    for file, start, end, expected in INLINE.get(name, []):
        with (folder / file).open(encoding="utf-8-sig") as source:
            raw = "".join(itertools.islice(source, start - 1, end)).rstrip("\n")
        if hashlib.sha256(raw.encode()).hexdigest() != expected:
            sys.exit(f"Review the changed notice in {name}/{file} in scripts/licences.py.")
        if raw.startswith("/*"):
            text = re.sub(r"^ \* ?", "", raw[2:-2], flags=re.M)
        else:
            text = re.sub(r"^[ \t]*// ?", "", raw, flags=re.M)
        if name == "image":
            yield "This software is based in part on the work of the Independent JPEG Group."
        yield f"{name}/{file}\n\n" + textwrap.indent(text.strip(), "    ")


def has_terms(licence, texts):
    return any(all(phrase in text for phrase in TERMS[licence]) for text in texts)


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
    files.extend(folder / file for file in IN_FOLDER.get(name, ()))
    texts = [read(f) for f in files]
    if not files and name in STANDARD:
        other, file = STANDARD[name]
        texts.append(read(folders[other] / file))
    if not files and name in MIT_NOTICES and licence == "MIT":
        terms = read(ROOT / "LICENSE").split("\n\n", 2)[2]
        texts.append("MIT License\n\n" + MIT_NOTICES[name] + "\n\n" + terms)
    # Some packages have a COPYRIGHT or COPYING file that only points at the actual terms.
    terms = [re.sub(r"[^a-z0-9]+", " ", text.lower()) for text in texts]
    for options in choices:
        chosen = next((option for option in options if has_terms(option, terms)), None)
        if not chosen:
            sys.exit(f"Supply the missing licence text for {name} {package['version']} ({' OR '.join(options)}) in scripts/licences.py.")
        if len(choices) == 1 and (selected != licence or not files and len(options) > 1):
            licence += f" ({chosen} chosen)"
    if name in EMBEDDED:
        texts.append(read(folder / EMBEDDED[name]))
    texts.extend(inline_notices(name, folder))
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
