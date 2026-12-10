#!/usr/bin/env python3
"""End-to-end handover test: computer A backs up, computer B takes over the same backup,
both histories stay restorable, and cleanup on one computer never touches the other's.

Two computers are simulated on one machine with separate config folders (AEGIS_CONFIG_DIR) and AEGIS_HOSTNAME.
Starts and stops the agent itself (stdlib only).

Usage: e2e_handover.py <aegis-agent binary> <drive mount path>
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

API = "http://127.0.0.1:7878/v1"
# Unique per run, so reruns on the same drive start a fresh backup.
PASS = "e2e-handover-" + os.urandom(6).hex()


def call(method, path, body=None, expect=200):
    req = urllib.request.Request(
        API + path, method=method,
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


class Computer:
    """One simulated computer: its own config folder, host name and source folder."""

    def __init__(self, agent, work, name):
        self.agent, self.name = agent, name
        self.home = os.path.join(work, name)
        self.src = os.path.join(self.home, "Firma")
        os.makedirs(self.src, exist_ok=True)
        with open(os.path.join(self.src, f"{name}.txt"), "w") as f:
            f.write(f"from {name}")
        self.proc = None

    def __enter__(self):
        env = {**os.environ, "AEGIS_HOSTNAME": self.name,
               "XDG_CONFIG_HOME": os.path.join(self.home, "config"),
               "APPDATA": os.path.join(self.home, "config"),
               "AEGIS_CONFIG_DIR": os.path.join(self.home, "config"),
               "HOME": self.home}
        self.log = open(os.path.join(self.home, "agent.log"), "w")
        self.proc = subprocess.Popen([self.agent], env=env, stdout=self.log, stderr=self.log)
        deadline = time.time() + 30
        while True:
            try:
                call("GET", "/status")
                break
            except Exception:
                assert time.time() < deadline, "agent did not start"
                time.sleep(0.5)
        call("POST", "/config", {"backup_sources": [{"label": "Firma", "path": self.src}],
                                 "paranoid_mode": False})
        return self

    def __exit__(self, *exc):
        self.proc.terminate()
        self.proc.wait(30)
        self.log.close()

    def backup(self, drive_id):
        call("POST", "/backup/run", {"drive_id": drive_id, "passphrase": PASS})
        time.sleep(1)
        deadline = time.time() + 300
        while call("GET", "/status")["running"]:
            assert time.time() < deadline, "backup timed out"
            time.sleep(1)
        last = call("GET", "/status")["last_run"]
        assert last["status"] == "Success", last


# Each computer keeps 1 snapshot of its own and never backs up by itself.
OPTIONS = {
    "include_patterns": [], "exclude_patterns": [],
    "retention": {"enabled": True, "keep_last": 1, "keep_daily": 0, "keep_weekly": 0,
                  "keep_monthly": 0, "keep_yearly": 0, "min_snapshots": 1},
    "quick_verify": False, "deep_verify": False, "auto_backup_on_insert": False,
}


def setup(mount, label):
    """Sets up (or joins) a backup on the drive, then sets its options on this computer."""
    body = {"mount_path": mount, "label": label, "passphrase": PASS,
            "remember_passphrase": False, "paranoid_mode": False}
    req = urllib.request.Request(API + "/drives/setup", method="POST",
                                 data=json.dumps(body).encode(),
                                 headers={"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=300) as res:
            out = json.loads(res.read())
    except urllib.error.HTTPError as err:
        assert err.code == 409, err.read()
        # Drive already holds other backups (e.g. from e2e.py): make a separate one.
        out = call("POST", "/drives/setup", {**body, "new_instance": True})
    call("POST", "/drives/update", {"drive_id": out["drive_id"], "options": OPTIONS})
    return out


def drive_instances(mount):
    with open(os.path.join(mount, ".aegis", "drive.json")) as f:
        return set(json.load(f)["instances"])


def backup_folders(drive_id):
    return next(d["backup_sources"] for d in call("GET", "/status")["trusted_drives"]
                if d["drive_id"] == drive_id)


def by_host(snaps):
    out = {}
    for s in snaps:
        out.setdefault(s["hostname"], []).append(s)
    return out


def main():
    agent, mount = os.path.abspath(sys.argv[1]), sys.argv[2]
    work = tempfile.mkdtemp(prefix="aegis-handover-")

    step("computer A sets up and backs up twice (keeps 1)")
    with Computer(agent, work, "computer-a") as a:
        res = setup(mount, "Firma A")
        drive_id = res["drive_id"]
        assert not res["existing"], res
        a.backup(drive_id)
        a.backup(drive_id)

    step("computer B types the same passphrase and continues the backup")
    with Computer(agent, work, "computer-b") as b:
        res = setup(mount, "Firma")
        print("  setup:", res)
        assert res["existing"] and res["drive_id"] == drive_id, res
        prev = res["previous_computers"]
        assert prev[0]["host"] == "computer-a" and prev[0]["folders"] == [a.src], prev
        # This computer now backs up to the drive, so it no longer asks about the other backups.
        assert call("GET", "/status")["drive"]["unknown_backups"] == 0, call("GET", "/status")["drive"]

        step("computer B continues the same backup again: its folders stay as they are")
        before = backup_folders(drive_id)
        res = setup(mount, None)
        assert res["joined"] and res["added_folders"] == [], res
        assert backup_folders(drive_id) == before, (backup_folders(drive_id), before)
        b.backup(drive_id)
        b.backup(drive_id)

        step("both histories kept, cleanup stayed per computer")
        snaps = call("POST", "/snapshots", {"drive_id": drive_id, "passphrase": PASS})["snapshots"]
        hosts = by_host(snaps)
        print("  snapshots per computer:", {h: len(s) for h, s in hosts.items()})
        assert len(hosts["computer-a"]) == 1 and len(hosts["computer-b"]) == 1, hosts

        step("computer B restores computer A's backup")
        target = os.path.join(work, "restored-a")
        call("POST", "/restore", {"drive_id": drive_id, "snapshot_id": hosts["computer-a"][0]["id"],
                                  "target_path": target, "include_paths": [], "passphrase": PASS})
        got = [os.path.join(d, f) for d, _, fs in os.walk(target) for f in fs]
        assert len(got) == 1 and got[0].endswith("computer-a.txt"), got
        with open(got[0]) as f:
            assert f.read() == "from computer-a"

        step("passphrase sheet")
        sheet = call("POST", "/drives/passphrase-sheet", {"drive_id": drive_id})["html"]
        assert "Firma" in sheet

        step("computer B starts a new backup next to the others")
        other = {"mount_path": mount, "label": "Firma B", "passphrase": PASS + "-b",
                 "remember_passphrase": False, "paranoid_mode": False}
        before = drive_instances(mount)
        call("POST", "/drives/setup", other, expect=409)
        assert drive_instances(mount) == before, "a passphrase that opens nothing must create nothing"
        res = call("POST", "/drives/setup", {**other, "new_instance": True})
        assert not res["existing"] and res["drive_id"] not in before, res
        assert drive_instances(mount) == before | {res["drive_id"]}
        assert call("GET", "/status")["drive"]["unknown_backups"] == 0, call("GET", "/status")["drive"]

    step("computer C opens the backup only to get files back")
    with Computer(agent, work, "computer-c"):
        marker = os.path.join(mount, ".aegis", "drive.json")
        with open(marker, "rb") as f:
            marker_before = f.read()
        ro = {"mount_path": mount, "label": None, "passphrase": PASS + "-wrong",
              "remember_passphrase": False, "paranoid_mode": False, "restore_only": True}
        call("POST", "/drives/setup", ro, expect=409)
        res = call("POST", "/drives/setup", {**ro, "passphrase": PASS})
        assert res["existing"] and res["drive_id"] == drive_id, res
        with open(marker, "rb") as f:
            assert f.read() == marker_before, "restore-only must not change the drive"
        status = call("GET", "/status")
        assert status["trusted_drives"] == [], status["trusted_drives"]
        assert status["drive"]["unknown_backups"] == len(drive_instances(mount)), status["drive"]

        snaps = call("POST", "/snapshots", {"drive_id": drive_id, "passphrase": PASS})["snapshots"]
        assert len(snaps) == 2, snaps
        target = os.path.join(work, "restored-c")
        snap_b = by_host(snaps)["computer-b"][0]["id"]
        call("POST", "/restore", {"drive_id": drive_id, "snapshot_id": snap_b, "target_path": target,
                                  "include_paths": [], "passphrase": PASS})
        got = [os.path.join(d, f) for d, _, fs in os.walk(target) for f in fs]
        assert len(got) == 1 and got[0].endswith("computer-b.txt"), got

        call("POST", "/backup/run", {"drive_id": drive_id, "passphrase": PASS}, expect=400)
        time.sleep(1)
        assert not call("GET", "/status")["running"]
        snaps = call("POST", "/snapshots", {"drive_id": drive_id, "passphrase": PASS})["snapshots"]
        assert len(snaps) == 2, "no backup may run into a restore-only backup"

    step("computer A forgets the drive")
    with Computer(agent, work, "computer-a"):
        call("POST", "/drives/discontinue", {"drive_id": drive_id, "confirm_label": "Firma A"})
        status = call("GET", "/status")
        assert not any(d["drive_id"] == drive_id for d in status["trusted_drives"]), status
    with open(os.path.join(mount, ".aegis", "instances", drive_id, "instance.json")) as f:
        repo = os.path.join(mount, *json.load(f)["repo_path"].split("/"))
    assert len(os.listdir(os.path.join(repo, "snapshots"))) == 2, "forgetting must not touch the drive"

    shutil.rmtree(work, ignore_errors=True)
    print("HANDOVER E2E OK")


if __name__ == "__main__":
    main()
