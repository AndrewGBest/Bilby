# Crumpet Store's own stand-in for the module of this name that qBittorrent gives its search
# plugins. A plugin hands each result to prettyPrinter(); it is written out as one
# line, in the order qBittorrent uses:
#   link|name|size|seeds|leech|engine_url|desc_link|pub_date


def anySizeToBytes(size):
    """A size as a plugin found it ("1.4 GB", "700 MiB", 1024) in bytes, or -1."""
    if isinstance(size, (int, float)):
        return int(size)
    text = str(size).strip().replace(",", "")
    if not text:
        return -1
    number, unit = "", ""
    for char in text:
        if char.isdigit() or char == ".":
            number += char
        elif not char.isspace():
            unit += char
    try:
        value = float(number)
    except ValueError:
        return -1
    steps = {"": 0, "B": 0, "K": 1, "M": 2, "G": 3, "T": 4, "P": 5}
    return int(value * 1024 ** steps.get(unit[:1].upper(), 0))


def prettyPrinter(dictionary):
    def clean(value):
        return str(value).replace("|", " ").replace("\n", " ").replace("\r", " ").strip()

    fields = [
        clean(dictionary.get("link", "")),
        clean(dictionary.get("name", "")),
        str(anySizeToBytes(dictionary.get("size", -1))),
        clean(dictionary.get("seeds", -1)),
        clean(dictionary.get("leech", -1)),
        clean(dictionary.get("engine_url", "")),
        clean(dictionary.get("desc_link", "")),
        clean(dictionary.get("pub_date", -1)),
    ]
    print("|".join(fields), flush=True)
