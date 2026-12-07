#!/bin/sh
printf '%s\n' 'The Python observer is archived. See docs/python-archive.md.' \
    'For an existing recording, run: glitch summarize-ticks --capture <directory>' >&2
exit 2
