#!/bin/sh
printf '%s\n' 'The Python observer is archived. See https://github.com/glitch-trading/glitch-docs.' \
    'For an existing recording, run: glitch summarize-ticks --capture <directory>' >&2
exit 2
