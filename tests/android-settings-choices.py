#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Check native choice captions in a running, isolated English Fleet Reader on Android.

Launch with day launch -t android-material --android-device SERIAL --detach --grant notifications
and run this script with --serial SERIAL. This resets reader styles and leaves refresh automatic.
"""
import argparse
import json
import os
import subprocess
import time
import xml.etree.ElementTree as ET

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--serial", required=True)
parser.add_argument("--day", default="day")
parser.add_argument("--adb", default="adb")
args = parser.parse_args()


def drive(*steps):
    result = subprocess.run(
        [args.day, "drive", "-t", "android-material", "--steps-json", json.dumps(steps)],
        env={**os.environ, "ANDROID_SERIAL": args.serial},
        timeout=45, stdout=subprocess.PIPE, text=True,
    )
    if result.returncode:
        raise RuntimeError(result.stdout)


def caption(title, expected):
    # The native row combines the setting title and its selected option.
    # Fluent isolates interpolated numbers for bidirectional text.
    isolates = str.maketrans("", "", "\u2068\u2069")
    for _ in range(4):
        xml = subprocess.check_output(
            [args.adb, "-s", args.serial, "exec-out", "uiautomator", "dump", "/dev/tty"],
            timeout=30,
        )
        data, end, _ = xml.partition(b"</hierarchy>")
        if not end:
            raise RuntimeError("No accessibility hierarchy from uiautomator")
        tree = ET.fromstring(data + end)
        labels = [node.get("content-desc", "").translate(isolates) for node in tree.iter("node")]
        actual = [label for label in labels if label.startswith(title + ". ")]
        if actual == [f"{title}. {expected}"]:
            print("PASS", actual[0])
            return
        time.sleep(0.25)
    raise AssertionError(f"{title} expected {expected!r}, got {actual}")


def group(name):
    return {"tap": {"id": "prefs_group:" + name}}


back = {"nav_back": {}}
# A detached Android launch can return while adb is still forwarding the engine port.
# Only retry the initial connection, never a user interaction.
for attempt in range(5):
    try:
        drive({"wait_for": {"id": "nav", "timeout_secs": 30}})
        break
    except RuntimeError as error:
        if attempt == 4 or "engine connection lost" not in str(error):
            raise
        time.sleep(1)

drive({"toolbar": {"item": "settings"}}, group("articles"),
      {"select": {"id": "preview_lines_picker", "index": 3}})
caption("Preview lines", "3 lines")
drive(back, group("reader"), {"tap": {"id": "reader_reset_styles"}}, back, group("articles"))
caption("Preview lines", "2 lines")
drive(back, group("feeds"))
for index, label in [(1, "Manually"), (2, "Every 30 Minutes"), (4, "Every 2 Hours"), (0, "Automatic")]:
    drive({"select": {"id": "refresh_interval_picker", "index": index}})
    caption("Refresh Feeds", label)
drive({"close_window": {"window": "day.preferences"}})
