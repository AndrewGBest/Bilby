# Crumpet Store's own stand-in for the module of this name that qBittorrent gives its search
# plugins: fetching a page, and fetching a torrent file to a temporary place.

import gzip
import html
import io
import os
import re
import tempfile
import urllib.error
import urllib.request

headers = {"User-Agent": "Mozilla/5.0 (X11; Linux x86_64; rv:125.0) Gecko/20100101 Firefox/125.0"}


def htmlentitydecode(text):
    return html.unescape(text)


def _fetch(url, custom_headers=None, request_data=None):
    wanted = dict(headers)
    wanted.update(custom_headers or {})
    request = urllib.request.Request(url, request_data, wanted)
    with urllib.request.urlopen(request, timeout=20) as answer:
        data = answer.read(8 * 1024 * 1024)
        if data[:2] == b"\x1f\x8b":
            data = gzip.GzipFile(fileobj=io.BytesIO(data)).read()
        return data, answer.headers


def retrieve_url(url, custom_headers=None, request_data=None, **_):
    """The page at `url` as text; an empty text when it cannot be had."""
    try:
        data, answered = _fetch(url, custom_headers, request_data)
    except (urllib.error.URLError, OSError, ValueError):
        return ""
    charset = "utf-8"
    match = re.search(r"charset=([\w-]+)", answered.get("content-type", ""), re.I)
    if match:
        charset = match.group(1)
    try:
        return html.unescape(data.decode(charset, "replace"))
    except LookupError:
        return html.unescape(data.decode("utf-8", "replace"))


def download_file(url, referer=None):
    """Fetch a torrent file to a temporary place: answers "path url"."""
    extra = {"Referer": referer} if referer else None
    data, _ = _fetch(url, extra)
    handle, path = tempfile.mkstemp(suffix=".torrent")
    with os.fdopen(handle, "wb") as file:
        file.write(data)
    return path + " " + url
