#!/usr/bin/env python3
# Lightweight always-on health sampler for the eurorack-analyzer kiosk.
#
# Every INTERVAL seconds it appends one line to monitor.log capturing:
#   - board temp, throttle flags, core voltage  (why it might throttle)
#   - loadavg                                    (system pressure)
#   - the analyzer process's total + per-thread CPU over a 1 s window
#     (THE key signal: a single thread pegged near 100 % == our code
#      spinning; all threads modest while temp climbs == environmental)
#   - RSS                                        (leak watch)
#   - cumulative USB reconnect / under-voltage counts from dmesg
#     (the S-1 brownout storm that corrupts capture)
#
# Deliberately dependency-free and Python 3.5 compatible (Raspbian Stretch):
# no f-strings, no datetime timespec. Runs as the pi user; dmesg is readable
# without root on this image.

import os
import re
import subprocess
import sys
import time
from datetime import datetime

INTERVAL = 15.0          # seconds between samples
SAMPLE_WINDOW = 1.0      # per-thread CPU measurement window
CLK_TCK = os.sysconf("SC_CLK_TCK") if hasattr(os, "sysconf") else 100
MAX_BYTES = 8 * 1024 * 1024
LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "diagnostics", "monitor.log")
LOG = os.path.abspath(LOG)
PROC_MATCH = "eurorack-analyz"   # /proc comm is truncated to 15 chars


def sh(cmd):
    try:
        return subprocess.check_output(cmd, shell=True, stderr=subprocess.DEVNULL).decode("utf-8", "replace").strip()
    except Exception:
        return ""


def find_pid():
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        try:
            with open("/proc/%s/comm" % pid) as f:
                if f.read().strip().startswith(PROC_MATCH):
                    return int(pid)
        except IOError:
            continue
    return None


def thread_jiffies(pid):
    # {tid: (name, utime+stime)}
    out = {}
    taskdir = "/proc/%d/task" % pid
    try:
        tids = os.listdir(taskdir)
    except OSError:
        return out
    for tid in tids:
        try:
            with open("%s/%s/stat" % (taskdir, tid)) as f:
                data = f.read()
        except IOError:
            continue
        # fields after the last ')' — comm can contain spaces/parens
        rest = data[data.rfind(")") + 2:].split()
        try:
            utime = int(rest[11])   # 14th field overall
            stime = int(rest[12])   # 15th
        except (IndexError, ValueError):
            continue
        name = ""
        try:
            with open("%s/%s/comm" % (taskdir, tid)) as f:
                name = f.read().strip()
        except IOError:
            pass
        out[tid] = (name, utime + stime)
    return out


def rss_mb(pid):
    try:
        with open("/proc/%d/status" % pid) as f:
            for line in f:
                if line.startswith("VmRSS:"):
                    return round(int(line.split()[1]) / 1024.0, 1)
    except IOError:
        pass
    return -1


def sample_threads(pid):
    a = thread_jiffies(pid)
    time.sleep(SAMPLE_WINDOW)
    b = thread_jiffies(pid)
    rows = []
    for tid, (name, jb) in b.items():
        if tid in a:
            dj = jb - a[tid][1]
            pct = 100.0 * dj / (CLK_TCK * SAMPLE_WINDOW)
            rows.append((pct, tid, name))
    rows.sort(reverse=True)
    total = sum(r[0] for r in rows)
    top = ",".join("%s:%s=%.0f" % (tid, name or "?", pct) for pct, tid, name in rows[:4] if pct >= 1.0)
    return total, top or "-"


def rotate():
    try:
        if os.path.getsize(LOG) > MAX_BYTES:
            os.replace(LOG, LOG + ".1")
    except OSError:
        pass


def main():
    os.makedirs(os.path.dirname(LOG), exist_ok=True)
    while True:
        start = time.time()
        ts = datetime.now().strftime("%Y-%m-%dT%H:%M:%S")
        temp = sh("vcgencmd measure_temp").replace("temp=", "")
        throttled = sh("vcgencmd get_throttled").replace("throttled=", "")
        volt = sh("vcgencmd measure_volts core").replace("volt=", "")
        try:
            with open("/proc/loadavg") as f:
                load = f.read().split()[0]
        except IOError:
            load = "?"
        usb = sh("dmesg | grep -c -iE 'usb 1-1.*(disconnect|new (full|high)-speed)'") or "?"
        uv = sh("dmesg | grep -c -i 'Under-voltage detected'") or "?"

        pid = find_pid()
        if pid:
            cpu, threads = sample_threads(pid)
            rss = rss_mb(pid)
            appfields = "app_pid=%d app_cpu=%.0f app_rss_mb=%.1f threads=\"%s\"" % (pid, cpu, rss, threads)
        else:
            appfields = "app_pid=none app_cpu=0 app_rss_mb=-1 threads=\"-\""

        line = ("ts=%s temp=%s throttled=%s volt=%s load=%s %s usb_events=%s undervolt_events=%s\n"
                % (ts, temp, throttled, volt, load, appfields, usb, uv))
        rotate()
        try:
            with open(LOG, "a") as f:
                f.write(line)
        except IOError as e:
            sys.stderr.write("monitor: write failed: %s\n" % e)

        elapsed = time.time() - start
        time.sleep(max(1.0, INTERVAL - elapsed))


if __name__ == "__main__":
    main()
