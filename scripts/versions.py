"""What the nightly run on GitHub knows about the newest Claude Code and Codex.

  python scripts/versions.py newest                                      say the newest version of each
  python scripts/versions.py starts <agent> <version> <folder>          see that the program in this folder starts
  python scripts/versions.py result <agent> <version> <outcome> <log>    say what a run of `dev.py test --agent` came to
  python scripts/versions.py record <result>...                          write the list and open the issues

The list is `versions.json` on the branch `versions`, which holds nothing else.
"""

import base64
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

AGENTS = {
    "claude_code": {"name": "Claude Code", "program": "claude.exe", "package": "@anthropic-ai/claude-code"},
    "codex": {"name": "Codex", "program": "codex.exe", "package": "@openai/codex"},
}
DOES_NOT_START = "It does not start as it should: "
BRANCH = "versions"
FILE = "versions.json"
FIRST = {
    "format": 1,
    "claude_code": {"tried": ["2.1.312"], "breaks": {}},
    "codex": {"tried": ["0.164.0", "0.180.0"], "breaks": {}},
}
# All results together have to fit into one environment variable of Linux (128 KiB) and an issue into 65,536 characters.
MOST_TEXTS = 20
MOST_OF_A_TEXT = 1500


def order(version):
    return [int(part) for part in version.split(".")]


def checked(version):
    if not isinstance(version, str) or not re.fullmatch(r"\d{1,9}\.\d{1,9}\.\d{1,9}", version, re.A):
        raise ValueError(f"{version!r} is not a version such as 2.1.312")
    return version


def newest(package):
    address = f"https://registry.npmjs.org/-/package/{urllib.parse.quote(package, safe='@')}/dist-tags"
    with urllib.request.urlopen(address, timeout=60) as answer:
        return checked(json.load(answer)["latest"])


def why_it_does_not_start(agent, version, folder, wait=120):
    name = AGENTS[agent]["program"]
    programs = list(Path(folder).rglob(name))
    if len(programs) != 1:
        return f"the package has {len(programs)} files named {name}"
    try:
        ran = subprocess.run([programs[0], "--version"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=wait)
    except subprocess.TimeoutExpired:
        return f"--version did not end within {wait} s"
    except OSError as error:
        return str(error)
    said = ran.stdout.decode(errors="replace").strip()
    if ran.returncode or version not in said.split():
        return f"--version ended with {ran.returncode} and said: {said}"
    print(said)
    return None


def result(agent, version, outcome, log):
    """None if neither the program nor the tests were started: that says nothing about the version."""
    import dev

    tried = {"agent": agent, "version": checked(version), "starts": True, "failed": [], "said": []}
    if outcome == "success":
        return tried
    if outcome != "failure":
        return None
    # For GitHub, `dev.py` says each fault a second time, in one line.
    log = re.sub(r"^::error .*\n?", "", log, flags=re.M)
    if found := re.search(f"^{DOES_NOT_START}", log, re.M):
        return {**tried, "starts": False, "said": [["What it said", log[found.start():].strip()[:MOST_OF_A_TEXT]]]}
    if not re.search(r"^In crates/\S+(, which has ended with .*)?:$", log, re.M):
        return None
    faults = dev.faults(log)
    failed = [name for name, _ in faults] + re.findall(r"^test ([\w:]+)(?: - should panic)? \.\.\. FAILED$", log, re.M)
    end = log.strip()[-MOST_OF_A_TEXT:]
    if stuck := re.search(r"^test: nothing has happened for .* These do not end: (.*)$", log, re.M):
        failed += [name for name in stuck[1].split(", ") if re.fullmatch(r"[\w:]+", name)]
        end = log[stuck.start():][:MOST_OF_A_TEXT]
    tried["failed"] = list(dict.fromkeys(failed))
    tried["said"] = [[name, said.strip()[:MOST_OF_A_TEXT]] for name, said in faults[:MOST_TEXTS]] or [["What the run said", end]]
    return tried


def works(tried):
    return not tried["failed"] and not tried["said"]


def in_words(test):
    return re.sub(r"^live_(changes_of_)?(claude_code|codex)_", "", test.split("::")[-1]).replace("_", " ")


def reason(tried):
    if not tried["starts"]:
        return "It does not start as it should"
    if not tried["failed"]:
        return "Our tests with it broke off"
    more = len(tried["failed"]) - 1
    return f'Fails our test "{in_words(tried["failed"][0])[:150]}"' + (f" and {more} more" if more else "")


def with_result(versions, tried):
    """A version is in one of the two places. While it breaks, its reason stays, for a person may have written a better one."""
    version = checked(tried["version"])
    of_agent = versions[tried["agent"]]
    others = [each for each in of_agent["tried"] if each != version]
    breaks = {each: why for each, why in of_agent["breaks"].items() if each != version}
    if works(tried):
        others.append(version)
    else:
        breaks[version] = of_agent["breaks"].get(version) or reason(tried)
    of_agent = {"tried": sorted(others, key=order), "breaks": {each: breaks[each] for each in sorted(breaks, key=order)}}
    return {**versions, tried["agent"]: of_agent}


def issue(tried, titles, run):
    """None if there is nothing to say, or if it was said on another night."""
    name = AGENTS[tried["agent"]]["name"]
    title = f"{name} {checked(tried['version'])} breaks our tests"
    if works(tried) or title in titles:
        return None
    failed = tried["failed"]
    lines = [f"The nightly tests of `master` fail with {name} {tried['version']}: {run}", ""]
    if tried["starts"]:
        lines += [f"- `{test}`" for test in failed] or ["The tests broke off, and no single one was named."]
    else:
        lines += ["It was installed, but does not start as it should, so no test ran."]
    for title_of_it, said in tried["said"]:
        fence = "`" * (max(map(len, re.findall("`+", said)), default=0) + 3)
        lines += ["", f"### {title_of_it}", "", fence, said, fence]
    if len(failed) > MOST_TEXTS:
        lines += ["", "What the others said is in the log of the run."]
    return {"title": title, "body": "\n".join(lines)}


def ask(method, path, body=None):
    address = f"{os.environ['GITHUB_API_URL']}/repos/{os.environ['GITHUB_REPOSITORY']}/{path}"
    headers = {"Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}", "Accept": "application/vnd.github+json"}
    request = urllib.request.Request(address, json.dumps(body).encode() if body else None, headers, method=method)
    with urllib.request.urlopen(request, timeout=60) as answer:
        return json.load(answer)


def kept(ask):
    """The list and the commit it is from, or the first list and no commit."""
    try:
        commit = ask("GET", f"git/ref/heads/{BRANCH}")["object"]["sha"]
    except urllib.error.HTTPError as error:
        if error.code != 404:
            raise
        return FIRST, None
    return json.loads(base64.b64decode(ask("GET", f"contents/{FILE}?ref={commit}")["content"])), commit


def keep(ask, versions, commit, message):
    content = json.dumps(versions, indent=2, ensure_ascii=False) + "\n"
    tree = ask("POST", "git/trees", {"tree": [{"path": FILE, "mode": "100644", "type": "blob", "content": content}]})["sha"]
    made = ask("POST", "git/commits", {"message": message, "tree": tree, "parents": [commit] if commit else []})["sha"]
    if commit:
        ask("PATCH", f"git/refs/heads/{BRANCH}", {"sha": made})
    else:
        ask("POST", "git/refs", {"ref": f"refs/heads/{BRANCH}", "sha": made})


def our_titles(ask):
    """Only of issues that a workflow has opened: with the title of somebody else's, ours would never come."""
    titles, page = set(), 1
    while True:
        issues = ask("GET", f"issues?state=all&creator=github-actions%5Bbot%5D&per_page=100&page={page}")
        titles.update(each["title"] for each in issues)
        if len(issues) < 100:
            return titles
        page += 1


def record(results, run, ask=ask):
    before, commit = kept(ask)
    versions = before
    for tried in results:
        versions = with_result(versions, tried)
        print(f"{AGENTS[tried['agent']]['name']} {tried['version']}: {'works' if works(tried) else reason(tried)}")
    if versions != before or not commit:
        said = ", ".join(f"{AGENTS[tried['agent']]['name']} {tried['version']}" for tried in results)
        keep(ask, versions, commit, f"Tried {said}")
    if all(map(works, results)):
        return
    titles = our_titles(ask)
    for tried in results:
        if new := issue(tried, titles, run):
            print(f"opened {ask('POST', 'issues', new)['html_url']}")


def main(what=None, *args):
    if what == "newest" and not args:
        for agent, about in AGENTS.items():
            print(f"{agent}={newest(about['package'])}")
    elif what == "starts" and len(args) == 3 and args[0] in AGENTS:
        if why := why_it_does_not_start(*args):
            print(DOES_NOT_START + why)
            sys.exit(1)
    elif what == "result" and len(args) == 4 and args[0] in AGENTS:
        agent, version, outcome, log = args
        log = Path(log)
        tried = result(agent, version, outcome, log.read_text(encoding="utf-8", errors="replace") if log.exists() else "")
        if not tried:
            sys.exit(f"{AGENTS[agent]['name']} {version} was not tried: its tests did not run")
        print(f"{agent}={json.dumps(tried, ensure_ascii=False)}")
    elif what == "record" and args:
        # A result is empty if its agent was not tried.
        results = [json.loads(each) for each in args if each]
        if results:
            record(results, os.environ["RUN"])
        else:
            print("Nothing was tried")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(*sys.argv[1:])
