#!/usr/bin/env python3
"""Crumpet Store's translations: gather the English, write what Slint reads.

    python3 scripts/i18n.py          gather, then write the .po files
    python3 scripts/i18n.py --check  the same, but fail if anything would change or
                                     any translation is missing, left over or broken

The English text is written once, where it is used:
  * `@tr("...")` in crates/app/ui/*.slint (the interface);
  * string literals in the app's and the core's Rust code (notices, errors, what an
    install did), and the summaries in the lists the store carries.

It is gathered into crates/app/i18n/en.json. Each other language is a file beside
it, English text to translated text (a list of forms for text that counts things).
From those, crates/app/i18n/po/<language>/LC_MESSAGES/crumpet-store.po is written for Slint (Slint looks for the package's own name),
which builds the translations into the program.
"""
import glob, json, os, re, sys

from crates import folder

# Crumpet Fetch's crates, whose words the store shows: finding, accounts, installing.
FETCH = ("crumpet-fetch", "crumpet-fetch-accounts", "crumpet-fetch-install")

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
I18N = os.path.join(ROOT, "crates/app/i18n")
# Code: (its own name, gettext's rule for which form goes with a number, forms).
LANGUAGES = {
    "es": ("Español", "nplurals=2; plural=(n != 1);", 2),
    "fr": ("Français", "nplurals=2; plural=(n > 1);", 2),
    "de": ("Deutsch", "nplurals=2; plural=(n != 1);", 2),
    "pt": ("Português (Brasil)", "nplurals=2; plural=(n > 1);", 2),
    "it": ("Italiano", "nplurals=2; plural=(n != 1);", 2),
    "ru": ("Русский", "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<12 || n%100>14) ? 1 : 2);", 3),
    "zh": ("简体中文", "nplurals=1; plural=0;", 1),
    "ja": ("日本語", "nplurals=1; plural=0;", 1),
    "ko": ("한국어", "nplurals=1; plural=0;", 1),
    "hi": ("हिन्दी", "nplurals=2; plural=(n != 1);", 2),
    "ar": ("العربية", "nplurals=6; plural=(n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5);", 6),
}
# Messages the code puts together from parts, which no one literal holds.
PUT_TOGETHER = [
    "Makers' websites",
    # Under the two figures beside an app's main button, and where a log was saved.
    "reviews on {}", "stars on {}", "votes on {}", "installs a month", "downloads", "recommend it",
    "sharing it", "downloading it", "Saved to {}", "Made for this system",
    # One of the things that take room, in Settings.
    "Crumpet Store's cache",
    # How many players a game's "runs on Linux" answer rests on.
    "{} players reported on it at ProtonDB.",
    # How another source of an app differs, and what an app costs where nothing does.
    "reviewed", "sandboxed", "Free", "newer version ({})", "older version ({})", "Checksum (SHA-256)",
    # The security details in a word, and a licence's kind.
    "Sandboxed", "Proprietary",
    # Buttons to the other pages an app's makers name.
    "Donate", "Help",
    # What an app's permissions are about, on its security details.
    "Files", "Network", "Devices",
    # What a post of an app's makers carries beside its words.
    "video",
    # What a review on Steam says of a game, in place of stars.
    "Recommended",
    "Installed",
    # A word on a tile for an app its source calls deprecated.
    "Deprecated",
    "today", "yesterday",
    # What kind of match found a search's result, in a word on its card.
    "Name", "Developer", "Tag", "Description", "Family", "Source",
    # Texts the gathering below passes over: a one-letter word, a semicolon, a line
    # that starts like a command, one word in the core.
    "C library", "Interface", "of recent versions", "Show it in your downloads folder; unpack and run it from there",
    # The on-screen keyboard's wide keys.
    "space", "delete", "search", "shift", "enter", "done", "New line",
    # An achievement earned before its store noted when.
    "Earned",
    # Kinds of what comes with a GOG game.
    "Music", "Manual", "Wallpapers", "Artwork", "Guide", "Video", "Avatars", "Add-ons",
]
# Counts the code makes without naming both forms where it does (`plural(n, "app")`,
# and how long ago a date was, in the core). The rest are found by `counted(` and
# `trn(` in the Rust code.
COUNTED = [
    ("{n} app", "{n} apps"), ("{n} update", "{n} updates"),
    ("{n} day ago", "{n} days ago"), ("{n} week ago", "{n} weeks ago"), ("{n} month ago", "{n} months ago"), ("{n} year ago", "{n} years ago"),
]
COUNTED_CALL = re.compile(r'\b(?:counted|trn|trn_shown)\(\s*(?:[^"()]*?,\s*)?"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"', re.S)
# Parts of the app whose text nobody is shown: they talk to the system, not the person.
NOT_SHOWN = {"main.rs", "askpass.rs", "instance.rs", "osk.rs", "sound.rs", "i18n.rs"}
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')


def unescape(text):
    return (text.replace('\\"', '"').replace("\\n", "\n").replace("\\'", "'").replace("\\\\", "\\"))


def slint_strings():
    """(context, text, plural or None) for every @tr in the interface."""
    found = []
    for path in sorted(glob.glob(os.path.join(ROOT, "crates/app/ui/*.slint"))):
        component = ""
        for line in open(path, encoding="utf-8"):
            declared = re.match(r"\s*(?:export\s+)?(?:component|global)\s+([A-Za-z0-9_-]+)", line)
            if declared and not line.startswith((" ", "\t")):
                component = declared.group(1)
            if line.strip().startswith("//"):
                continue
            for at in re.finditer(r"@tr\(", line):
                rest = line[at.end():]
                first = LITERAL.match(rest)
                if not first:
                    raise SystemExit(f"{path}: @tr without a text: {line.strip()[:80]}")
                context, text, after = component, first.group(1), rest[first.end():]
                arrow = re.match(r"\s*=>\s*", after)
                if arrow:
                    second = LITERAL.match(after[arrow.end():])
                    context, text, after = text, second.group(1), after[arrow.end() + second.end():]
                bar = re.match(r"\s*\|\s*", after)
                plural = LITERAL.match(after[bar.end():]).group(1) if bar else None
                found.append((unescape(context), unescape(text), unescape(plural) if plural else None))
    return found


def gap(text):
    """Rust's "{name}" and "{:?}" are all one kind of gap to a translator: "{}"."""
    text = text.replace("{{", "\x00").replace("}}", "\x01")
    text = re.sub(r"\{[^{}]*\}", "{}", text)
    return text.replace("\x00", "{").replace("\x01", "}")


def rust_strings():
    """Text the Rust code puts on screen: literals of two words or more outside tests."""
    found = []
    paths = []
    for crate in FETCH:
        paths += sorted(glob.glob(os.path.join(folder(crate), "src/**/*.rs"), recursive=True))
    app = os.path.join(ROOT, "crates/app/src")
    paths += sorted(os.path.join(app, name) for name in os.listdir(app) if name.endswith(".rs") and name not in NOT_SHOWN)
    for path in paths:
        # recipe.rs speaks to whoever writes a recipe, at a terminal; categories/map.rs
        # holds other stores' names for kinds of app, compared and never shown.
        if path.endswith(("demo.rs", "i18n.rs", "tests.rs", "recipe.rs", os.path.join("categories", "map.rs"))):
            continue
        source = open(path, encoding="utf-8").read()
        tests = source.find("#[cfg(test)]")
        source = source[:tests] if tests > 0 else source
        # A literal may run over several lines with a trailing backslash.
        source = re.sub(r"\\\n\s*", "", source)
        own = os.path.dirname(path) == app or path.endswith(("lib.rs", "os.rs", "categories.rs"))
        for line in source.split("\n"):
            stripped = line.strip()
            if stripped.startswith(("//", "#[", "eprintln!", "println!", "debug_assert", "assert")) or ".expect(" in line:
                continue
            # Names of folders and marks in files, which nobody is shown.
            if "(not shown)" in line:
                continue
            for literal in LITERAL.finditer(line):
                text = unescape(literal.group(1))
                # Two words, or a word beside something filled in ("{} ratings").
                words = re.search(r"[A-Za-z]{2,}[ ’'][A-Za-z]{2,}|\{[^{}]*\} ?[A-Za-z]{3,}|[A-Za-z]{3,} ?\{[^{}]*\}", text)
                one_word = own and re.fullmatch(r"[A-Z][a-z]{2,}(…|\.)?", text)
                # Commands, file contents and the like are not for people to read.
                code = "\n" in text or re.search(r"[;=$<>|\\]|--|\./|^[a-z-]+ [a-z-]+ ", text)
                if not (words or one_word) or code or text.startswith(("http", "/", "bilby ", "crumpet-store: ")):
                    continue
                found.append(gap(text))
    return found


def rust_counted():
    """(singular, plural) for every count the Rust code names both forms of."""
    found = []
    # The store's own, and the engine's and its sign-in window's, wherever Cargo has them.
    paths = glob.glob(os.path.join(ROOT, "crates/app/src/**/*.rs"), recursive=True)
    for crate in FETCH + ("crumpet-fetch-signin",):
        paths += glob.glob(os.path.join(folder(crate), "src/**/*.rs"), recursive=True)
    for path in sorted(paths):
        if path.endswith(("demo.rs", "i18n.rs", "tests.rs")):
            continue
        source = open(path, encoding="utf-8").read()
        tests = source.find("#[cfg(test)]")
        source = source[:tests] if tests > 0 else source
        found += [(unescape(one), unescape(many)) for one, many in COUNTED_CALL.findall(source)]
    return found


def data_strings():
    """The summaries and labels in the lists the store carries."""
    found = []

    def walk(node, keys):
        if isinstance(node, dict):
            for key, value in node.items():
                if key in keys and isinstance(value, str) and re.search(r"[A-Za-z]{2,}", value):
                    found.append(value)
                else:
                    walk(value, keys)
        elif isinstance(node, list):
            for value in node:
                walk(value, keys)

    for name, keys in (("essentials", {"summary"}), ("web", {"summary"}), ("index", {"summary", "description"}), ("related", {"label", "note", "summary"}), ("alike", {"summary"})):
        data = json.load(open(os.path.join(folder("crumpet-fetch"), "data", name + ".json"), encoding="utf-8"))
        data.pop("_comment", None) if isinstance(data, dict) else None
        walk(data, keys)
    # What each group of apps of a kind is called ("Video players"), not its members' names.
    alike = json.load(open(os.path.join(folder("crumpet-fetch"), "data", "alike.json"), encoding="utf-8"))
    found += [group["name"] for group in alike.get("groups", [])]
    return found


def gaps_of(text):
    """How many things are filled in. "{}" and "{0}" are the same gap written two ways."""
    names = re.findall(r"\{([^{}]*)\}", text)
    return (len([n for n in names if n != "n"]), "n" in names)


def po_text(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def po_for(code, translations, interface):
    name, rule, forms = LANGUAGES[code]
    out = ['msgid ""', 'msgstr ""', f'"Language: {code}\\n"', '"Content-Type: text/plain; charset=UTF-8\\n"', f'"Plural-Forms: {rule}\\n"', ""]
    for context, text, plural in interface:
        translated = translations.get(text)
        if plural:
            if not (isinstance(translated, list) and len(translated) == forms):
                continue
            out += [f"msgctxt {po_text(context)}", f"msgid {po_text(text)}", f"msgid_plural {po_text(plural)}"]
            out += [f"msgstr[{n}] {po_text(form)}" for n, form in enumerate(translated)]
        else:
            if not (isinstance(translated, str) and translated):
                continue
            out += [f"msgctxt {po_text(context)}", f"msgid {po_text(text)}", f"msgstr {po_text(translated)}"]
        out.append("")
    return "\n".join(out)


def main():
    check = "--check" in sys.argv
    interface = sorted(set(slint_strings()), key=lambda entry: (entry[1], entry[0]))
    plurals = sorted({(text, plural) for _, text, plural in interface if plural} | set(COUNTED) | set(rust_counted()))
    counted = {text for text, _ in plurals}
    ui = sorted({text for _, text, plural in interface if not plural})
    # A count is translated as one, in each form, not as a message as well.
    forms = {gap(form) for pair in plurals for form in pair}
    messages = sorted(m for m in set(rust_strings()) | set(data_strings()) | set(PUT_TOGETHER) if m not in forms)
    english = {"interface": ui, "counted": [list(pair) for pair in plurals], "messages": [m for m in messages if m not in counted]}
    wanted = {os.path.join(I18N, "en.json"): json.dumps(english, ensure_ascii=False, indent=1) + "\n"}
    every = set(ui) | set(english["messages"]) | counted
    problems = []
    for code in LANGUAGES:
        path = os.path.join(I18N, code + ".json")
        translations = json.load(open(path, encoding="utf-8")) if os.path.exists(path) else {}
        for text, translated in sorted(translations.items()):
            for form in translated if isinstance(translated, list) else [translated]:
                if gaps_of(text) != gaps_of(form):
                    problems.append(f"{code}: the gaps differ: {text!r} -> {form!r}")
            if isinstance(translated, list) != (text in counted) or (text in counted and len(translated) != LANGUAGES[code][2]):
                problems.append(f"{code}: {text!r} needs {LANGUAGES[code][2] if text in counted else 'one'} form(s)")
        missing = sorted(every - set(translations))
        stale = sorted(set(translations) - every)
        if missing or stale:
            problems.append(f"{code}: {len(missing)} not translated, {len(stale)} no longer used")
        if not os.path.exists(path):
            wanted[path] = "{}\n"
        wanted[os.path.join(I18N, "po", code, "LC_MESSAGES", "crumpet-store.po")] = po_for(code, translations, interface)
    changed = []
    for path, text in wanted.items():
        if not os.path.exists(path) or open(path, encoding="utf-8").read() != text:
            changed.append(os.path.relpath(path, ROOT))
            if not check:
                os.makedirs(os.path.dirname(path), exist_ok=True)
                open(path, "w", encoding="utf-8").write(text)
    print(f"{len(ui)} interface texts, {len(plurals)} counted, {len(english['messages'])} messages")
    for problem in problems:
        print(problem)
    if check and changed:
        problems.append("out of date, run scripts/i18n.py: " + ", ".join(changed))
    # Every problem fails the check, not only files out of date: a translation with
    # a gap missing shows the person a broken sentence.
    if check and problems:
        raise SystemExit(problems[-1] if len(problems) == 1 else f"{len(problems)} problems, listed above")


if __name__ == "__main__":
    main()
