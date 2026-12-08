"""Wrap generated Binance CSV in a deterministic single-member ZIP."""

import sys
import zipfile

with zipfile.ZipFile(sys.stdout.buffer, "w") as archive:
    archive.writestr(zipfile.ZipInfo(sys.argv[1]), sys.stdin.buffer.read())
