#!/usr/bin/env python3
"""cover.py <root>: a made-up program whose picture has the screen (run/display/gui_hide), until <root>/cover is gone.
SPDX-License-Identifier: AGPL-3.0-or-later"""
import fcntl
import os
import sys
import time

ROOT = sys.argv[1]
PATH = ROOT + "/data/tinkerglass/run/display/gui_hide"
MOST_S = 60

with open(PATH, "w") as lease:
    fcntl.flock(lease, fcntl.LOCK_EX)
    lease.write(f"{os.getpid()} alpha=0 keys=158\n")
    lease.flush()
    end = time.time() + MOST_S
    while os.path.exists(ROOT + "/cover") and time.time() < end:
        time.sleep(0.05)
    os.unlink(PATH)
