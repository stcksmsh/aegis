#!/usr/bin/env python3
"""End-to-end test: drives a running aegis-agent over its HTTP API against a real
(virtual) drive. Stdlib only, so it runs on every CI OS.

Usage: e2e.py <drive mount path> [--eject]
Needs the agent listening on 127.0.0.1:7878 with restic available.
"""
import json
import os
import shutil
import sys
import tempfile
import time
import urllib.error
import urllib.request

API = "http://127.0.0.1:7878/v1"
PASS = "e2e-orbit-candle-river"


def call(method, path, body=None, expect=200):
    req = urllib.request.Request(
        API + path,
        method=method,
        data=None if body is None else json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(req, timeout=300) as res:
            status, text = res.status, res.read().decode()
    except urllib.error.HTTPError as err:
        status, text = err.code, err.read().decode()
    assert status == expect, f"{method} {path}: HTTP {status} (want {expect}): {text}"
    try:
        return json.loads(text)
    except ValueError:
        return text


def step(msg):
    print(f"--- {msg}", flush=True)


def wait_for(what, check, timeout=120):
    deadline = time.time() + timeout
    while time.time() < deadline:
        value = check()
        if value:
            return value
        time.sleep(1)
    raise AssertionError(f"timed out waiting for {what}")


def main():
    mount = sys.argv[1]
    eject = "--eject" in sys.argv

    step("agent up")
    wait_for("agent", lambda: _try(lambda: call("GET", "/status")))
    print(call("GET", "/preflight"))

    work = tempfile.mkdtemp(prefix="aegis-e2e-")
    src = os.path.join(work, "Docs")
    os.makedirs(os.path.join(src, "Taxes"))
    files = {
        "a.txt": b"hello",
        os.path.join("Taxes", "2025 return [final].pdf"): os.urandom(200_000),
        "notes.md": b"# notes",
    }
    for rel, data in files.items():
        with open(os.path.join(src, rel), "wb") as f:
            f.write(data)

    step("config")
    call("POST", "/config", {"backup_sources": [{"label": "Docs", "path": src}], "paranoid_mode": False})
    # Each backup's own options, set after its setup.
    options = {
        "include_patterns": [], "exclude_patterns": [],
        "retention": {"enabled": False, "keep_last": 0, "keep_daily": 0, "keep_weekly": 0,
                      "keep_monthly": 0, "keep_yearly": 0, "min_snapshots": 3},
        "quick_verify": True, "deep_verify": False, "auto_backup_on_insert": False,
    }

    def options_of(backup_id):
        return next(d for d in call("GET", "/status")["trusted_drives"] if d["drive_id"] == backup_id)["options"]

    if sys.platform != "linux":
        step("drive listed in Add drive")
        def listed():
            devs = call("GET", "/devices")["devices"]
            mounts = [m for d in devs for p in d["partitions"] for m in p["mountpoints"]]
            print("  mounts:", mounts)
            return any(os.path.normcase(m.rstrip("\\/")) == os.path.normcase(mount.rstrip("\\/")) for m in mounts)
        wait_for("drive in /devices", listed, 30)

    step("setup drive")
    drive_id = call("POST", "/drives/setup", {
        "mount_path": mount, "label": "E2E", "passphrase": PASS,
        "remember_passphrase": False, "paranoid_mode": False,
    })["drive_id"]
    assert os.path.exists(os.path.join(mount, ".aegis", "drive.json"))
    call("POST", "/drives/update", {"drive_id": drive_id, "options": options})
    assert not options_of(drive_id)["remember_passphrase"], "setup keeps the backup's own choice"

    step("backup")
    call("POST", "/backup/run", {"drive_id": drive_id, "passphrase": PASS})
    wait_for("backup to finish", lambda: not call("GET", "/status")["running"], 300)
    last = call("GET", "/status")["last_run"]
    print("  last_run:", last)
    assert last["status"] == "Success", last

    step("test restore after the first backup")
    def tested():
        st = call("GET", "/status")
        mine = next(d for d in st["trusted_drives"] if d["drive_id"] == drive_id)
        return not st["restore_test_drive_ids"] and mine.get("restore_test")
    first = wait_for("test restore", tested, 120)
    assert first["ok"] is True, first
    temps = {tempfile.gettempdir()} | {os.environ[v] for v in ("TMP", "TEMP", "TMPDIR") if os.environ.get(v)}
    left = [n for t in temps if os.path.isdir(t) for n in os.listdir(t) if n.startswith("aegis-restore-test-")]
    assert not left, left

    step("check that restore works, on demand")
    time.sleep(1.1)
    again = call("POST", "/restore/test", {"drive_id": drive_id, "passphrase": PASS})["result"]
    assert again["ok"] is True and again["epoch"] > first["epoch"], again
    mine = next(d for d in call("GET", "/status")["trusted_drives"] if d["drive_id"] == drive_id)
    assert mine["restore_test"] == again, mine
    left = [n for t in temps if os.path.isdir(t) for n in os.listdir(t) if n.startswith("aegis-restore-test-")]
    assert not left, left

    step("snapshots + stats")
    snaps = call("POST", "/snapshots", {"drive_id": drive_id, "passphrase": PASS})["snapshots"]
    assert len(snaps) == 1, snaps
    snap = snaps[0]["id"]
    stats = call("POST", "/snapshots/stats", {"drive_id": drive_id, "snapshot_id": snap, "passphrase": PASS})
    assert stats["total_file_count"] >= len(files), stats

    step("wrong passphrase")
    msg = call("POST", "/snapshots", {"drive_id": drive_id, "passphrase": "nope"}, expect=400)
    assert "Wrong passphrase" in str(msg), msg

    step("browse")
    root = call("POST", "/snapshots/browse", {"drive_id": drive_id, "snapshot_id": snap, "passphrase": PASS})["entries"]
    print("  root:", [e["name"] for e in root])
    docs = next(e for e in root if e["name"] == "Docs")
    inner = call("POST", "/snapshots/browse", {"drive_id": drive_id, "snapshot_id": snap,
                                               "path": docs["path"], "passphrase": PASS})["entries"]
    taxes = next(e for e in inner if e["name"] == "Taxes")
    tax_files = call("POST", "/snapshots/browse", {"drive_id": drive_id, "snapshot_id": snap,
                                                   "path": taxes["path"], "passphrase": PASS})["entries"]
    pdf = next(e for e in tax_files if e["name"].endswith(".pdf"))
    print("  pdf path:", pdf["path"])

    step("restore one plain file")
    plain = next(e for e in inner if e["name"] == "a.txt")
    print("  include path:", plain["path"])
    t0 = os.path.join(work, "Plain")
    call("POST", "/restore", {"drive_id": drive_id, "snapshot_id": snap, "target_path": t0,
                              "include_paths": [plain["path"]], "passphrase": PASS})
    got = sorted(os.path.relpath(os.path.join(d, f), t0) for d, _, fs in os.walk(t0) for f in fs)
    print("  restored:", got)
    assert got == [os.path.join("Docs", "a.txt")], got

    step("restore one file (name has [ ])")
    target = os.path.join(work, "Restored")
    call("POST", "/restore", {"drive_id": drive_id, "snapshot_id": snap, "target_path": target,
                              "include_paths": [pdf["path"]], "passphrase": PASS})
    got = sorted(os.path.relpath(os.path.join(d, f), target) for d, _, fs in os.walk(target) for f in fs)
    print("  restored:", got)
    want = os.path.join("Docs", "Taxes", "2025 return [final].pdf")
    assert got == [want], got
    with open(os.path.join(target, want), "rb") as f:
        assert f.read() == files[os.path.join("Taxes", "2025 return [final].pdf")]

    step("restore 2 picked files into a new folder on the Desktop")
    picked = [plain["path"], next(e for e in inner if e["name"] == "notes.md")["path"]]
    want_two = {os.path.join("Docs", "a.txt"): b"hello", os.path.join("Docs", "notes.md"): b"# notes"}

    def restored_files(folder):
        return {os.path.relpath(os.path.join(d, f), folder): open(os.path.join(d, f), "rb").read()
                for d, _, fs in os.walk(folder) for f in fs}

    name = f"Restored e2e {os.getpid()}"
    homes = {os.path.normcase(os.path.realpath(os.path.expanduser(p))) for p in ("~", "~/Desktop")}
    made = []
    try:
        for want_name in (name, f"{name} (2)"):
            res = call("POST", "/restore", {"drive_id": drive_id, "snapshot_id": snap, "new_folder": name,
                                            "include_paths": picked, "passphrase": PASS})
            made.append(res["target_path"])
            assert os.path.basename(res["target_path"]) == want_name, res
            assert os.path.normcase(os.path.realpath(os.path.dirname(res["target_path"]))) in homes, res
            assert restored_files(res["target_path"]) == want_two
    finally:
        for folder in made:
            shutil.rmtree(folder, ignore_errors=True)

    step("restore 2 picked files into a chosen folder")
    chosen = os.path.join(work, "Chosen")
    os.makedirs(chosen)
    with open(os.path.join(chosen, "keep.txt"), "wb") as f:
        f.write(b"KEEP")
    res = call("POST", "/restore", {"drive_id": drive_id, "snapshot_id": snap, "target_path": chosen,
                                    "include_paths": picked, "passphrase": PASS})
    assert res["target_path"] == chosen, res
    assert restored_files(chosen) == {**want_two, "keep.txt": b"KEEP"}

    step("restore everything never overwrites")
    mine = os.path.join(target, want)
    with open(mine, "wb") as f:
        f.write(b"MINE")
    call("POST", "/restore", {"drive_id": drive_id, "snapshot_id": snap, "target_path": target,
                              "include_paths": [], "passphrase": PASS})
    with open(mine, "rb") as f:
        assert f.read() == b"MINE", "restore overwrote an existing file"
    with open(os.path.join(target, "Docs", "a.txt"), "rb") as f:
        assert f.read() == b"hello"

    step("restore kit on drive")
    kit = os.path.join(mount, "AEGIS-RESTORE")
    with open(os.path.join(kit, "kit.json")) as f:
        print("  kit.json:", json.load(f))
    for name in ["README.txt", "restore-windows.bat", "restore-mac.command", "restore-linux.sh"]:
        assert os.path.isfile(os.path.join(kit, name)), name
    if sys.platform != "win32" and os.path.isfile(os.path.join(kit, "restic", "SHA256SUMS")):
        import subprocess
        home = os.path.join(work, "kit-home")
        os.makedirs(home)
        shim = os.path.join(work, "shim")  # don't open a file manager on the test machine
        os.makedirs(shim)
        for tool in ("open", "xdg-open"):
            with open(os.path.join(shim, tool), "w") as f:
                f.write("#!/bin/sh\n")
            os.chmod(os.path.join(shim, tool), 0o755)
        env = {**os.environ, "HOME": home, "PATH": shim + os.pathsep + os.environ["PATH"]}
        out = subprocess.run(["bash", os.path.join(kit, "restore-linux.sh")], input=PASS + "\n\n\n",
                             env=env, capture_output=True, text=True, timeout=300)
        print(out.stdout[-500:], out.stderr[-500:])
        restored = [os.path.join(d, f) for d, _, fs in os.walk(home) for f in fs if f == "a.txt"]
        assert len(restored) == 1, out.stdout
        with open(restored[0], "rb") as f:
            assert f.read() == b"hello"

    step("status shows drive + space")
    drive = call("GET", "/status")["drive"]
    print("  drive:", drive)
    assert drive["connected"] and drive["trusted"], drive

    step("second backup on the same drive needs explicit consent")
    other = {"mount_path": mount, "label": "E2E other", "passphrase": PASS + "-2",
             "remember_passphrase": False, "paranoid_mode": False}
    call("POST", "/drives/setup", other, expect=409)
    other_id = call("POST", "/drives/setup", {**other, "new_instance": True})["drive_id"]
    assert other_id != drive_id
    call("POST", "/drives/update", {"drive_id": other_id, "options": options})

    step("options of one backup leave the other alone")
    first_options = options_of(drive_id)
    call("POST", "/drives/update", {"drive_id": other_id, "options": {"exclude_patterns": ["*.iso"]}})
    assert options_of(other_id)["exclude_patterns"] == ["*.iso"]
    assert options_of(drive_id) == first_options
    # What the Cleanup and Reminders dialogs send: the whole cleanup rule, and one field.
    retention = {**options_of(other_id)["retention"], "keep_daily": 14}
    call("POST", "/drives/update", {"drive_id": other_id, "options": {"retention": retention}})
    call("POST", "/drives/update", {"drive_id": other_id, "options": {"reminder_days": 3}})
    assert options_of(other_id)["retention"] == retention
    assert options_of(other_id)["reminder_days"] == 3
    assert options_of(drive_id) == first_options
    with open(os.path.join(mount, ".aegis", "drive.json")) as f:
        marker = json.load(f)
    assert marker["drive_format"] == 2 and len(marker["instances"]) == 2, marker
    assert sorted(call("GET", "/status")["drive"]["instance_ids"]) == sorted([drive_id, other_id])
    call("POST", "/backup/run", {"drive_id": other_id, "passphrase": PASS + "-2"})
    wait_for("second backup", lambda: not call("GET", "/status")["running"], 300)
    assert call("GET", "/status")["last_run"]["status"] == "Success"
    snaps = call("POST", "/snapshots", {"drive_id": drive_id, "passphrase": PASS})["snapshots"]
    assert len(snaps) == 1, "backups of the two instances must not mix"

    step("passphrase finds its own backup")
    again = call("POST", "/drives/setup", {**other, "label": "E2E again", "passphrase": PASS})
    assert again["drive_id"] == drive_id, again

    def opens(passphrase):
        assert call("POST", "/snapshots", {"drive_id": drive_id, "passphrase": passphrase})["snapshots"]

    def refused(passphrase):
        res = call("POST", "/snapshots", {"drive_id": drive_id, "passphrase": passphrase},
                   expect=400)
        assert "Wrong passphrase" in str(res), res

    step("recovery passphrase, then get files back with it")
    rec = call("POST", "/drives/recovery-passphrase", {"drive_id": drive_id, "passphrase": PASS})
    recovery = rec["passphrase"]
    assert len(recovery.split(" ")) == 4 and rec["replaced"] is False, rec["replaced"]
    assert recovery not in json.dumps(call("GET", "/status")), "never stored or shown again"
    assert next(d for d in call("GET", "/status")["trusted_drives"]
                if d["drive_id"] == drive_id)["recovery_passphrase"] is True
    t_rec = os.path.join(work, "WithRecovery")
    call("POST", "/restore", {"drive_id": drive_id, "snapshot_id": snap, "target_path": t_rec,
                              "include_paths": [plain["path"]], "passphrase": recovery})
    with open(os.path.join(t_rec, "Docs", "a.txt"), "rb") as f:
        assert f.read() == b"hello"

    step("change passphrase")
    new = PASS + "-changed"
    same = call("POST", "/drives/change-passphrase",
                {"drive_id": drive_id, "passphrase": PASS, "new_passphrase": PASS}, expect=400)
    assert same == "same_passphrase", same
    wrong = call("POST", "/drives/change-passphrase",
                 {"drive_id": drive_id, "passphrase": "not-the-passphrase", "new_passphrase": new},
                 expect=400)
    assert "wrong_passphrase" in str(wrong), wrong
    opens(PASS)  # a refused change changes nothing
    res = call("POST", "/drives/change-passphrase",
               {"drive_id": drive_id, "passphrase": PASS, "new_passphrase": new})
    assert res == {"recovery_kept": False}, res
    refused(PASS)  # the old passphrase no longer opens the backup
    opens(new)
    opens(recovery)  # the recovery passphrase survives a change

    step("a new recovery passphrase replaces this computer's earlier one")
    rec2 = call("POST", "/drives/recovery-passphrase", {"drive_id": drive_id, "passphrase": new})
    assert rec2["replaced"] is True and rec2["passphrase"] != recovery
    refused(recovery)
    opens(rec2["passphrase"])
    opens(new)

    step("many files changed at once: old versions are kept until confirmed")
    other_pass = PASS + "-2"

    def back_up_other():
        call("POST", "/backup/run", {"drive_id": other_id, "passphrase": other_pass})
        wait_for("backup", lambda: not call("GET", "/status")["running"], 300)
        assert call("GET", "/status")["last_run"]["status"] == "Success"

    def versions():
        return len(call("POST", "/snapshots", {"drive_id": other_id, "passphrase": other_pass})["snapshots"])

    keep_one = {"enabled": True, "keep_last": 1, "keep_daily": 0, "keep_weekly": 0,
                "keep_monthly": 0, "keep_yearly": 0, "min_snapshots": 1}
    call("POST", "/drives/update", {"drive_id": other_id, "options": {"retention": keep_one}})
    many = os.path.join(src, "Many")
    os.makedirs(many)

    def write_many(text):
        for i in range(300):
            with open(os.path.join(many, f"{i}.txt"), "w") as f:
                f.write(f"{text} {i}")
    write_many("v1")
    back_up_other()  # 300 new files: not a mass change
    assert not options_of(other_id).get("cleanup_hold"), options_of(other_id)
    assert versions() == 1, "cleanup runs without a hold"
    write_many("version two")  # 300 of 303 files changed
    back_up_other()
    assert options_of(other_id).get("cleanup_hold") is True, options_of(other_id)
    assert versions() == 2, "a held backup deletes no old version"
    assert call("POST", "/drives/confirm-changes", {"drive_id": other_id}) == {"status": "confirmed"}
    assert not options_of(other_id).get("cleanup_hold")
    back_up_other()
    assert versions() == 1, "cleanup runs again after Everything is fine"

    step("one backup's problem stays while the other backup on the drive succeeds")
    call("POST", "/backup/run", {"drive_id": drive_id, "passphrase": "not-the-passphrase"})
    wait_for("failed backup", lambda: not call("GET", "/status")["running"], 300)
    runs = call("GET", "/status")["last_runs"]
    assert runs[drive_id]["status"] == "Failed" and runs[drive_id]["code"] == "wrong_passphrase", runs
    assert "not-the-passphrase" not in json.dumps(runs)
    back_up_other()
    runs = call("GET", "/status")["last_runs"]
    assert runs[drive_id]["code"] == "wrong_passphrase", runs
    assert runs[other_id]["status"] == "Success", runs

    step("Stop: the backup ends and its card goes back to how it was")
    big = os.path.join(src, "Big")
    os.makedirs(big)
    for i in range(40):
        with open(os.path.join(big, f"{i}.bin"), "wb") as f:
            f.write(os.urandom(2_000_000))
    before = call("GET", "/status")["last_runs"][other_id]
    call("POST", "/backup/run", {"drive_id": other_id, "passphrase": other_pass})
    # Accepted once the backup has started; until then the agent answers 400.
    deadline = time.time() + 30
    while _try(lambda: call("POST", "/backup/cancel", {"drive_id": other_id}, expect=204)) is None:
        assert time.time() < deadline, "Stop was never accepted"
        time.sleep(0.05)
    wait_for("stopped backup to end", lambda: not call("GET", "/status")["running"], 120)
    status = call("GET", "/status")
    assert other_id in status["stopped_drive_ids"], status["stopped_drive_ids"]
    assert status["last_runs"][other_id] == before, "a stopped backup is not a problem"
    call("POST", "/backup/cancel", {"drive_id": other_id}, expect=400)  # nothing left to stop
    shutil.rmtree(big)

    step("report a problem")
    conf = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "apps", "ui", "src-tauri", "tauri.conf.json")
    with open(conf, encoding="utf-8") as f:
        version = json.load(f)["version"]
    report = call("GET", "/report")
    assert report.startswith(f"Aegis {version}\n"), report[:200]
    home = os.path.expanduser("~")
    assert home not in report and home.replace("\\", "\\\\") not in report, "home folder in the report"
    saved_dir = tempfile.mkdtemp(prefix="aegis-e2e-report-")
    saved = os.path.join(saved_dir, "Aegis log.txt")
    call("POST", "/report/save", {"path": saved}, expect=204)
    with open(saved, encoding="utf-8") as f:
        full = f.read()
    assert full.startswith(f"Aegis {version}\n") and home not in full, full[:200]
    call("POST", "/report/save", {"path": os.path.join(saved_dir, "log.sh")}, expect=400)
    assert not os.path.exists(os.path.join(saved_dir, "log.sh"))
    shutil.rmtree(saved_dir)

    if eject:
        step("eject")
        call("POST", "/drives/eject", {"mount_path": mount})
        wait_for("volume gone", lambda: not os.path.exists(mount), 30)
        wait_for("status disconnected", lambda: not call("GET", "/status")["drive"]["connected"], 30)

    print("E2E OK")


def _try(fn):
    try:
        return fn()
    except Exception:
        return None


if __name__ == "__main__":
    main()
