#!/usr/bin/env python3
"""Read-only Primary Linux diagnostics; no packages, privilege or tuning required.

Usage: initial | final | {debug,clippy,release} -- COMMAND [ARG ...]
The command inherits cwd, environment, limits and stdio. Diagnostic exceptions do
not change its result. A daemon THREAD samples every 10 seconds (at most 180
samples); Event/join stops it, so there is no monitor process/group to kill.
Only cancellation signals are forwarded to the exact live command PID.

Output contains allowlisted metrics, not environment/cmdline/core contents. File
walks occur only before/after debug, with 5-second/100,000-entry caps per root.
They count regular files without following symlinks or crossing filesystems;
logical/allocated bytes count directory entries (hard links may be counted twice).
Partial scans, inaccessible metrics and truncated inventories are explicit.
Sampling and scans add overhead; this is evidence collection, not a repair.
"""

import collections
import datetime
import json
import os
from pathlib import Path
import re
import signal
import stat
import subprocess
import sys
import tempfile
import threading
import time


def emit(event, **values):
    print("[ci-resource] " + json.dumps({
        "utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "event": event, **values,
    }, ensure_ascii=True), flush=True)


def safe(function, *args, **kwargs):
    try:
        return function(*args, **kwargs)
    except Exception as error:
        # Do not expose exception text: it may contain command arguments.
        try:
            emit("unavailable", collector=function.__name__, error=type(error).__name__)
        except Exception:
            pass


def read(path, limit=4096):
    try:
        with open(path, encoding="utf-8", errors="replace") as stream:
            text = stream.read(limit + 1)
        return text[:limit].strip() + (" [truncated]" if len(text) > limit else "")
    except OSError:
        return "unavailable"


def roots():
    return dict(workspace=str(Path.cwd()), target=str(Path.cwd() / "target"),
                temporary=tempfile.gettempdir(), runner_temporary=os.environ.get("RUNNER_TEMP", "/tmp"),
                crashes="/var/crash", coredumps="/var/lib/systemd/coredump")


def disks():
    result = {}
    for label, path in {"root": "/", **roots()}.items():
        try:
            s = os.statvfs(path)
            result[label] = dict(bytes=s.f_blocks * s.f_frsize,
                                 available_bytes=s.f_bavail * s.f_frsize,
                                 inodes=s.f_files, available_inodes=s.f_favail)
        except OSError:
            result[label] = "unavailable"
    return result


def cgroups():
    """Resolve the process's actual mount-relative cgroup, including ancestors."""
    membership = [line.split(":", 2) for line in read("/proc/self/cgroup").splitlines()]
    mounts = read("/proc/self/mountinfo", 65536).splitlines()
    result = []
    for line in mounts:
        if " - " not in line:
            continue
        left, right = line.split(" - ", 1)
        fields, fs = left.split(), right.split()
        if fs[0] not in ("cgroup", "cgroup2"):
            continue
        v2 = fs[0] == "cgroup2"
        if not v2 and "memory" not in fs[2].split(","):
            continue
        for entry in membership:
            if len(entry) != 3 or not (entry[0] == "0" if v2 else "memory" in entry[1].split(",")):
                continue
            unescape = lambda s: re.sub(r"\\([0-7]{3})", lambda m: chr(int(m[1], 8)), s)
            mount, mount_root = Path(unescape(fields[4])), Path(unescape(fields[3]))
            try:
                relative = Path(entry[2]).relative_to(mount_root)
            except ValueError:
                continue
            if ".." in relative.parts:
                continue
            current = mount / relative
            files = ("memory.current", "memory.peak", "memory.max", "memory.high",
                     "memory.swap.current", "memory.swap.max", "memory.events",
                     "memory.pressure", "cpu.max", "cpu.stat", "cpu.pressure", "io.pressure") if v2 else (
                         "memory.usage_in_bytes", "memory.max_usage_in_bytes", "memory.limit_in_bytes",
                         "memory.failcnt", "memory.oom_control", "memory.memsw.usage_in_bytes",
                         "memory.memsw.limit_in_bytes")
            for _ in range(8):
                result.append({"path": str(current), "version": 2 if v2 else 1,
                               "metrics": {f: read(current / f, 1024) for f in files}})
                if current == mount:
                    break
                current = current.parent
            else:
                result.append({"ancestors": "truncated at 8"})
    return result or "unavailable (no resolved memory cgroup)"


def processes(limit):
    rows, errors, scanned, complete = [], 0, 0, False
    deadline = time.monotonic() + 2
    page_kib = os.sysconf("SC_PAGE_SIZE") // 1024
    with os.scandir("/proc") as entries:
        for entry in entries:
            if not entry.name.isdecimal():
                continue
            if scanned >= 8192 or time.monotonic() >= deadline:
                break
            scanned += 1
            try:
                text = (Path(entry.path) / "stat").read_text()
                end = text.rindex(")")
                fields = text[end + 2:].split()
                try:
                    artifact = any(p.startswith(".cernic-") for p in Path(os.readlink(
                        Path(entry.path) / "exe")).parts)
                except OSError:
                    artifact = False
                rows.append(dict(pid=int(entry.name), ppid=int(fields[1]), pgid=int(fields[2]),
                                 sid=int(fields[3]), state=fields[0], rss_kib=int(fields[21]) * page_kib,
                                 start_ticks=int(fields[19]), cpu_ticks=int(fields[11]) + int(fields[12]),
                                 name=text[text.index("(") + 1:end][:64], cernic_artifact=artifact))
            except (OSError, ValueError, IndexError):
                errors += 1  # Processes can exit while being inspected.
        else:
            complete = True
    rows.sort(key=lambda row: row["rss_kib"], reverse=True)
    related = [r for r in rows if r["cernic_artifact"] or re.match(
        r"^(cargo|rustc|clippy|cernic|native|shift|program|cc|gcc|collect2|ld|lld|apport|systemd-coredum|sleep)", r["name"])]
    return dict(scanned=scanned, scan_complete=complete, disappeared_or_denied=errors,
                states=dict(collections.Counter(r["state"] for r in rows)), largest=rows[:limit],
                inventory_truncated=len(rows) > limit,
                related_count=len(related), related_truncated=len(related) > limit,
                related=related[:limit] if limit > 8 else [])


def snapshot(label, inventory=False):
    memory = {}
    for line in read("/proc/meminfo").splitlines():
        key, _, value = line.partition(":")
        if key in ("MemTotal", "MemAvailable", "SwapTotal", "SwapFree", "Dirty", "Writeback"):
            memory[key] = value.strip()
    if "SwapTotal" in memory and "SwapFree" in memory:
        memory["SwapUsed"] = str(int(memory["SwapTotal"].split()[0]) - int(memory["SwapFree"].split()[0])) + " kB"
    emit(label, memory=memory or "unavailable", cgroups=cgroups(),
         pressure={kind: read("/proc/pressure/" + kind, 512) for kind in ("cpu", "io", "memory")},
         load=read("/proc/loadavg", 128), disks=disks(), processes=processes(40 if inventory else 8))


def command(args):
    # Only fixed, read-only diagnostic commands call this. Never log argv/errors.
    try:
        r = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                           timeout=3, check=False)
        return r.returncode, r.stdout[:65536].decode("utf-8", "replace"), bool(r.stderr), len(r.stdout) > 65536
    except (OSError, subprocess.TimeoutExpired):
        return None, "", True, False


def collectors():
    for unit in ("apport.service", "systemd-coredump.socket"):
        rc, text, warning, truncated = command([
            "systemctl", "show", unit, "--no-pager", "--property=LoadState,ActiveState,SubState,Result"])
        emit("collector", unit=unit, status=text.strip() if rc == 0 else "unavailable",
             returncode=rc, warning=warning, truncated=truncated)
    # Only documented configuration keys; do not dump arbitrary configuration.
    for path, keys in [("/etc/default/apport", {"enabled"}),
                       ("/etc/systemd/coredump.conf", {"Storage", "Compress", "ProcessSizeMax", "ExternalSizeMax", "MaxUse", "KeepFree"})]:
        settings = {}
        text = read(path)
        for line in text.splitlines():
            key, sep, value = line.strip().partition("=")
            if sep and key in keys:
                settings[key] = value[:128]
        emit("collector_config", path=path, available=text != "unavailable", settings=settings,
             note="base file only; defaults/drop-ins may apply")


def journal():
    # Summarize records rather than print messages (which can contain argv).
    for label, selector in [("kernel_resource_events", ["-k", "--grep=oom|Out of memory|Killed process|No space left|resource limit"]),
                            ("crash_collector_events", ["-u", "apport.service", "-u", "systemd-coredump@*"])]:
        rc, text, warning, truncated = command([
            "journalctl", "--no-pager", "--quiet", "-b", "--since=-30min", "-n", "40", "-o", "json",
            "--output-fields=__REALTIME_TIMESTAMP,_COMM,_PID,MESSAGE", *selector])
        counts, timestamps = collections.Counter(), []
        for line in text.splitlines():
            try:
                record = json.loads(line)
            except ValueError:
                continue
            message = str(record.get("MESSAGE", ""))
            for category, pattern in [("oom", r"oom|Out of memory|Killed process"),
                                      ("disk", r"No space left"), ("limit", r"resource limit"),
                                      ("crash", r"core|crash|dump")]:
                if re.search(pattern, message, re.I):
                    counts[category] += 1
            timestamps.append(str(record.get("__REALTIME_TIMESTAMP", ""))[:24])
        emit(label, returncode=rc, warning=warning, truncated=truncated, counts=dict(counts),
             timestamps=timestamps[-40:], note="accessible last 40 matches/30min only; empty does not prove absence")


def scan(label, root):
    """Metadata only; anchored, iterative traversal with constant descriptor use.

    Queued nodes retain parent/name/inode metadata, not descriptors or full paths.
    Reopen their checked component chains from the pinned root, refusing symlinks
    and changed identities at EVERY component. At most three directory descriptors
    are held, including scandir's duplicate. Reopening costs O(depth) per directory;
    this work shares the deadline. Root path components also refuse symlinks.

    Deadlines are cooperative: no further traversal starts after observed expiry,
    but a blocked filesystem operation cannot be interrupted. Concurrent renames
    are not a snapshot: descriptors designate the directory objects already opened.
    """
    deadline = time.monotonic() + 5
    totals = collections.defaultdict(lambda: dict(files=0, logical_bytes=0, allocated_bytes=0))
    count, errors, partial, root_fd = 0, 0, False, None

    class ScanStopped(Exception):
        pass

    def checkpoint():
        nonlocal partial
        if time.monotonic() >= deadline:
            partial = True
            raise ScanStopped

    def open_directory(name, parent=None, identity=None):
        checkpoint()
        try:
            fd = os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC,
                         dir_fd=parent)
        except OSError:
            checkpoint()
            raise
        try:
            checkpoint()
            metadata = os.fstat(fd)
            checkpoint()
            if identity is not None and (metadata.st_dev, metadata.st_ino) != identity:
                raise OSError("directory identity changed")
            return fd, metadata
        except BaseException:
            os.close(fd)
            raise

    try:
        # Resolve the root without following symlinks in its intermediate components.
        root_fd, metadata = open_directory("/")
        for component in Path(os.path.abspath(root)).parts[1:]:
            next_fd, metadata = open_directory(component, root_fd)
            os.close(root_fd)
            root_fd = next_fd
        device = metadata.st_dev
        pending = [None]  # Node: (parent, name, device, inode, in_target, in_temporary).
        while pending:
            checkpoint()
            node = pending.pop()
            chain, ancestor = [], node
            while ancestor is not None:
                checkpoint()
                chain.append(ancestor)
                ancestor = ancestor[0]
            current_fd = None
            try:
                parent_fd = root_fd
                for component in reversed(chain):
                    next_fd, _ = open_directory(component[1], parent_fd, component[2:4])
                    if current_fd is not None:
                        os.close(current_fd)
                    current_fd = parent_fd = next_fd
                checkpoint()
                with os.scandir(parent_fd) as entries:
                    checkpoint()
                    while True:
                        checkpoint()
                        try:
                            entry = next(entries)
                        except StopIteration:
                            checkpoint()
                            break
                        checkpoint()
                        count += 1
                        if count > 100000:
                            partial = True
                            raise ScanStopped  # The extra entry is not stat'ed or processed.
                        try:
                            s = entry.stat(follow_symlinks=False)
                        except OSError:
                            errors += 1
                            checkpoint()
                            continue
                        checkpoint()
                        if s.st_dev != device:
                            continue
                        in_target = node[4] if node is not None else label == "workspace" and entry.name == "target"
                        in_temporary = (node is not None and node[5]) or entry.name.startswith(".cernic-")
                        if stat.S_ISDIR(s.st_mode):
                            pending.append((node, entry.name, s.st_dev, s.st_ino, in_target, in_temporary))
                        elif stat.S_ISREG(s.st_mode):
                            buckets = ["all"]
                            if in_target:
                                buckets.append("cargo_target")
                            if in_temporary:
                                buckets.append("cernic_temporary")
                            if label in ("crashes", "coredumps") or entry.name == "core" or entry.name.startswith("core.") or entry.name.endswith((".core", ".crash")):
                                buckets.append("core_candidates")
                            for bucket in buckets:
                                t = totals[bucket]
                                t["files"] += 1
                                t["logical_bytes"] += s.st_size
                                t["allocated_bytes"] += s.st_blocks * 512
            except OSError:
                errors += 1
                checkpoint()
            finally:
                if current_fd is not None:
                    os.close(current_fd)
    except ScanStopped:
        pass
    except OSError:
        emit("artifact_scan", root=label, status="unavailable")
        return
    finally:
        if root_fd is not None:
            os.close(root_fd)
    emit("artifact_scan", root=label, totals=dict(totals), entries=count,
         partial=partial, inaccessible=errors, note="metadata; buckets overlap; names identify candidates, not proven cores; cooperative deadline")


def artifacts():
    seen = set()
    for label, path in roots().items():
        if label == "target" or path in seen:
            continue  # Target is measured during the workspace walk.
        seen.add(path)
        safe(scan, label, path)


def initial():
    emit("environment", cpu_count=os.cpu_count(), available_cpus=len(os.sched_getaffinity(0)),
         limits=read("/proc/self/limits"), core_pattern=read("/proc/sys/kernel/core_pattern", 512),
         note="no environment or process arguments collected; no limits changed")
    safe(collectors)
    safe(snapshot, "initial", True)
    safe(journal)


def run(label, argv):
    safe(snapshot, label + "_before", True)
    if label == "debug":
        safe(artifacts)
    stop = threading.Event()
    child, cancelled = None, 0

    def cancel(signum, _frame):
        nonlocal cancelled
        cancelled = signum
        stop.set()
        if child is not None and child.poll() is None:
            try:
                child.send_signal(signum)  # Exact live verification child, never a group.
            except ProcessLookupError:
                pass

    def monitor():
        for _ in range(180):
            if stop.wait(10):
                return
            safe(snapshot, label + "_sample")

    handlers = {s: signal.signal(s, cancel) for s in (signal.SIGTERM, signal.SIGINT)}
    thread = safe(threading.Thread, target=monitor, name="ci-resource-monitor", daemon=True)
    started = time.monotonic()
    try:
        if cancelled:
            return 128 + cancelled
        child = subprocess.Popen(argv)  # Preserve stdout/stderr, cwd, environment and limits.
        if cancelled:
            cancel(cancelled, None)
        if thread is not None:
            safe(thread.start)
        result = child.wait()
    except FileNotFoundError:
        result = 127
    except OSError:
        result = 126
    finally:
        stop.set()
        if thread is not None and thread.ident is not None:
            safe(thread.join, timeout=3)
        for s, handler in handlers.items():
            signal.signal(s, handler)
    status = 128 + cancelled if cancelled else (128 - result if result < 0 else result)
    safe(emit, "command_result", label=label, status=status, seconds=round(time.monotonic() - started, 3),
         monitor_alive=thread.is_alive() if thread is not None else False)
    if not cancelled:
        safe(snapshot, label + "_after", True)
        if label == "debug":
            safe(artifacts)
        safe(journal)
    return status


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1] in ("initial", "final"):
        if sys.argv[1] == "initial":
            safe(initial)
        else:
            safe(snapshot, "final", True)
            safe(collectors)
            safe(journal)
        sys.exit(0)
    if len(sys.argv) < 4 or sys.argv[1] not in ("debug", "clippy", "release") or sys.argv[2] != "--":
        sys.exit("usage: initial | final | {debug,clippy,release} -- COMMAND [ARG ...]")
    sys.exit(run(sys.argv[1], sys.argv[3:]))
