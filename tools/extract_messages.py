#!/usr/bin/env python3
"""Collects the messages passed to tr() / tr_args() in the Rust sources and
writes them as a gettext template (po/gcm.pot).

Only literal first arguments are extracted; the unit-test section of each
file (after #[cfg(test)]) is ignored.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
CALL = re.compile(r'\btr(?:_args)?\(\s*"((?:[^"\\]|\\.)*)"')
HEADER = '''# English messages of GCM (Rust).
msgid ""
msgstr ""
"Project-Id-Version: gcm\\n"
"Content-Type: text/plain; charset=UTF-8\\n"
"Content-Transfer-Encoding: 8bit\\n"
"Language: \\n"

'''


def messages():
    found = {}
    for path in sorted((ROOT / "src").rglob("*.rs")):
        text = path.read_text(encoding="utf-8").partition("#[cfg(test)]")[0]
        for line_no, line in enumerate(text.splitlines(), 1):
            for m in CALL.finditer(line):
                msgid = m.group(1)
                if msgid == "":
                    continue
                found.setdefault(msgid, []).append(f"{path.relative_to(ROOT)}:{line_no}")
    return found


def escape(s):
    return s.replace("\\", "\\\\").replace('"', '\\"')


def main(out):
    found = messages()
    with open(out, "w", encoding="utf-8") as f:
        f.write(HEADER)
        for msgid, refs in found.items():
            f.write("#: " + " ".join(refs) + "\n")
            f.write(f'msgid "{msgid}"\n')
            f.write('msgstr ""\n\n')
    print(f"{len(found)} messages written to {out}", file=sys.stderr)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else str(ROOT / "po" / "gcm.pot"))
