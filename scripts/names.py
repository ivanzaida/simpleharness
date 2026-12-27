import re


def plain(name):
    """`_ZN4lurq2ui5input9InputView7padding17h0123456789abcdefE` as `lurq::ui::input::InputView::padding`. A Mac has done the
    first half of it."""
    if found := re.match(r"_?ZN(.*)E$", name):
        rest, parts = found[1], []
        while number := re.match(r"\d+", rest):
            ends = number.end() + int(number[0])
            parts.append(rest[number.end() : ends])
            rest = rest[ends:]
        name = "::".join(parts)
    name = re.sub(r"::h[0-9a-f]{16}$", "", name).replace("..", "::")
    name = re.sub(r"(^|::)_\$", r"\1$", name)
    for mark, sign in {"LT": "<", "GT": ">", "RF": "&", "LP": "(", "RP": ")", "C": ",", "BP": "*"}.items():
        name = name.replace(f"${mark}$", sign)
    return re.sub(r"\$u([0-9a-f]+)\$", lambda code: chr(int(code[1], 16)), name)
