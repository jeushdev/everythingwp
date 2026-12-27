#!/usr/bin/env python3
"""Checks what an audit says about the inside of WordPress against the site itself.

    python3 practice/truth.py 8082

The practice site reports what it really runs with. The audit gets the same facts in its two
usual ways, from Site Health and from the server script, and every one has to agree.
"""
import json, os, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROGRAM = os.environ.get("EWP_PROGRAM", str(HERE.parent / "target/debug/everythingwp"))
SAVER = os.environ.get("EWP_SAVER", str(HERE / "save-site-health.mjs"))
LAB = os.environ.get("EWP_LAB", "/opt/everythingwp-practice")

# These move by themselves or are rounded, so a small difference is fine: a share, then a fixed amount.
LOOSE = {
    "database.bytes": (0.1, 200_000),
    "database.autoload_bytes": (0.05, 20_000),
    "hosting.disk_free_bytes": (0.1, 50_000_000),
}


def save_site_health(base, folder):
    """Signing in can fail while the site restarts, so it gets a second try."""
    for left in (1, 0):
        done = subprocess.run(["node", SAVER, base, folder], capture_output=True, text=True)
        if done.returncode == 0:
            return
        print("Saving Site Health failed:", done.stderr.strip()[-600:], flush=True)
        if not left:
            sys.exit(1)
        time.sleep(5)


def same(key, said, real):
    if key in LOOSE:
        share, fixed = LOOSE[key]
        return abs(said - real) <= max(real * share, fixed)
    if key == "hosting.php_version":
        return ".".join(said.split(".")[:2]) == real
    return said == real


def main():
    port = sys.argv[1]
    base, site = f"http://127.0.0.1:{port}", f"{LAB}/site-{port}/www"
    wp = ["php", f"{LAB}/wp-cli.phar", "--allow-root"]
    bad = 0
    # Once healthy, and once with everything inside at fault.
    for faults in [[], ["autoload", "debug", "late_cron", "low_memory", "inactive_plugins"]]:
        for f in faults:
            subprocess.run([HERE / "practice.sh", "on", f, port], check=True, capture_output=True)
        try:
            with tempfile.TemporaryDirectory() as tmp:
                # The database only estimates its size, and works that out again now and then.
                subprocess.run([*wp, f"--path={site}", "db", "optimize", "--quiet"], check=True, capture_output=True)
                real = json.load(urllib.request.urlopen(f"{base}/?practice_truth=1", timeout=60))
                save_site_health(base, tmp)
                # The script runs WP-CLI as the site's own user, who has to reach it.
                os.chmod(tmp, 0o755)
                shim = Path(tmp, "bin/wp")
                shim.parent.mkdir()
                shim.write_text(f'#!/bin/sh\nexec php "{LAB}/wp-cli.phar" --allow-root "$@"\n')
                shim.chmod(0o755)
                path = f"{shim.parent}:{os.environ['PATH']}"
                script = subprocess.run(["sh", HERE.parent / "server/everythingwp-server.sh", site], env={**os.environ, "PATH": path}, capture_output=True, text=True)
                Path(tmp, "server.txt").write_text(script.stdout)
                ways = {
                    "Site Health": ["--info", f"{tmp}/info.txt", "--status", f"{tmp}/status-saved.html"],
                    "server script": ["--server", f"{tmp}/server.txt"],
                }
                for way, args in ways.items():
                    out = Path(tmp, way.replace(" ", "-"))
                    done = subprocess.run([PROGRAM, "audit", base, "--allow-private", "--no-questions", "--out", out, *args], capture_output=True, text=True)
                    if not (out / "audit.json").exists():
                        sys.exit(f"The audit with {way} failed: {done.stdout}{done.stderr}")
                    facts = json.loads((out / "audit.json").read_text())["facts"]["site"]["facts"]
                    known = [k for k in real if k in facts]
                    wrong = [f"{k} is {facts[k]['value']}, but really {real[k]}" for k in known if not same(k, facts[k]["value"], real[k])]
                    if len(known) < 5:
                        wrong.append(f"only {len(known)} facts to compare")
                    bad += bool(wrong)
                    print("BAD " if wrong else "ok  ", way, "with faults" if faults else "healthy", f"({len(known)} facts)", *wrong, sep="  ")
                    print("       not compared:", ", ".join(k for k in facts if k not in real))
        finally:
            for f in faults:
                subprocess.run([HERE / "practice.sh", "off", f, port], check=True, capture_output=True)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
