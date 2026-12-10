# Crumpet Store's runner for a qBittorrent search plugin: what qBittorrent's own "nova2.py"
# does for one plugin. Started as
#   python3 run.py <folder of plugins> <plugin> <search words...>
# it prints the plugin's results, one to a line (see novaprinter.py). The first line
# says who the plugin is: "#name|<its name>|<its address>".

import importlib
import os
import sys
import urllib.parse


def main():
    if len(sys.argv) < 4:
        return 2
    folder, plugin, words = sys.argv[1], sys.argv[2], sys.argv[3:]
    # The stand-in modules beside this file, then the person's plugins.
    sys.path.insert(0, folder)
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    module = importlib.import_module(plugin)
    engine_class = getattr(module, plugin)
    name = str(getattr(engine_class, "name", plugin)).replace("|", " ").replace("\n", " ")
    address = str(getattr(engine_class, "url", "")).replace("|", " ").replace("\n", " ")
    print("#name|" + name + "|" + address, flush=True)
    supported = getattr(engine_class, "supported_categories", {"all": ""})
    # Software and games are what this store is for; a plugin that keeps neither
    # apart is asked for everything.
    asked = [category for category in ("software", "games") if category in supported] or ["all"]
    query = urllib.parse.quote(" ".join(words))
    engine = engine_class()
    for category in asked:
        engine.search(query, category)
    return 0


if __name__ == "__main__":
    sys.exit(main())
