#!/usr/bin/env python3
"""Extract the test-only corpus from duyet/vietnamese-wordlist (GPL-2.0).
Never bundle this data with the application.
"""
import hashlib
from pathlib import Path
import re
import sys
import unicodedata

source = Path(sys.argv[1]).read_bytes()
if hashlib.sha256(source).hexdigest() != "b83d49308336f12ca46d06287d8db6e2cdc7a725d9a9dac56930051775fafb90":
    sys.exit("Unexpected Viet74K revision. Review before updating the reference.")
text = unicodedata.normalize("NFC", source.decode("utf-8-sig").lower())
alphabet = set("abcdefghijklmnopqrstuvwxyzđ")
words = set()
for token in re.split(r"[\s-]+", text):
    base = {c for c in unicodedata.normalize("NFD", token) if not unicodedata.combining(c)}
    if base and base <= alphabet:
        words.add(token)
if len(words) != 9061:
    sys.exit(f"Unexpected corpus size {len(words)}")
print("\n".join(sorted(words)))
