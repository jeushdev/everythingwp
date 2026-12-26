#!/usr/bin/env python3
"""Switches each fault on, audits the practice site, and checks that exactly that fault is
reported. Run it after practice.sh setup:

    python3 practice/matrix.py 8082 [fault ...]
"""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROGRAM = os.environ.get("EWP_PROGRAM", str(HERE.parent / "target/debug/everythingwp"))
SAVER = os.environ.get("EWP_SAVER", str(HERE / "save-site-health.mjs"))

# fault: (problems it must cause, cause kind, needs the dashboard files, address path)
PAGE = {
    "healthy": (set(), "no_speed_problem", False, "/"),
    "slow_php": (set(), "slow_uncached", False, "/"),
    "slow_php+no_page_cache": ({"server-response", "page-cache"}, "no_page_cache", False, "/"),
    "slow_php@cart": ({"server-response"}, "slow_private_page", False, "/cart/"),
    "no_page_cache": (set(), "no_speed_problem", False, "/"),
    "no_compression": ({"compression"}, "no_speed_problem", False, "/"),
    "no_browser_cache": ({"browser-cache"}, "no_speed_problem", False, "/"),
    "redirects": ({"redirects"}, "no_speed_problem", False, "/start"),
    "big_images": ({"images"}, "large_files", False, "/"),
    # Large files that a phone never downloads, so nothing may be reported.
    "phone_images": (set(), "no_speed_problem", False, "/"),
    "lazy_main_image": (set(), "no_speed_problem", False, "/"),
    "head_scripts": ({"blocking-files"}, "no_speed_problem", False, "/"),
    "firewall": (set(), "blocked", False, "/"),
    "hostile_text": (set(), "no_speed_problem", True, "/"),
}
SITE = {
    "autoload": ({"autoloaded-options"}, "no_speed_problem", True, "/"),
    "autoload+slow_php+no_page_cache": ({"autoloaded-options", "server-response", "page-cache"}, "no_page_cache", True, "/"),
    "debug": ({"debug-mode"}, "no_speed_problem", True, "/"),
    "late_cron": ({"scheduled-tasks"}, "no_speed_problem", True, "/"),
    "low_memory": ({"memory-limit"}, "no_speed_problem", True, "/"),
    "old_plugins": ({"plugins"}, "no_speed_problem", True, "/"),
    "inactive_plugins": ({"plugins"}, "no_speed_problem", True, "/"),
}


# Words that the report must hold for a fault that is only a hint.
HINTS = {"lazy_main_image": "is set to load late"}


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


def practice(*args):
    subprocess.run([HERE / "practice.sh", *args], check=True, capture_output=True)


def main():
    port, wanted = sys.argv[1], sys.argv[2:]
    base, bad = f"http://127.0.0.1:{port}", 0
    for name, (problems, kind, files, path) in {**PAGE, **SITE}.items():
        if wanted and name not in wanted:
            continue
        faults = [f for f in name.split("@")[0].split("+") if f != "healthy"]
        for f in faults:
            practice("on", f, port)
        try:
            with tempfile.TemporaryDirectory() as tmp:
                cmd = [PROGRAM, "audit", base + path, "--allow-private", "--json", "--out", f"{tmp}/a"]
                if files:
                    save_site_health(base, tmp)
                    cmd += ["--info", f"{tmp}/info.txt", "--status", f"{tmp}/status-saved.html"]
                done = subprocess.run(cmd, capture_output=True, text=True)
                out = json.loads(done.stdout)
                if "likely_cause" not in out:
                    print("BAD ", name, out)
                    bad += 1
                    continue
                found = {p["check"] for p in out["problems"] if not p["check"].startswith("security-")}
                # An older practice site is rightly told to update.
                found.discard("wordpress-version")
                ok = found == problems and out["likely_cause"]["kind"] == kind
                html = Path(tmp, "a/report-technical.html").read_text() + Path(tmp, "a/report.html").read_text()
                ok = ok and HINTS.get(name, "") in html
                if name == "hostile_text":
                    ok = ok and "<script" not in html and "onerror=alert(1)>" not in html.replace("&gt;", "")
                    ok = ok and "IGNORE ALL" not in done.stdout and "IGNORE ALL" not in Path(tmp, "a/summary.md").read_text()
                bad += not ok
                print("ok  " if ok else "BAD ", name, sorted(found), out["likely_cause"]["kind"], out["likely_cause"]["how_sure"], "exit", done.returncode)
        finally:
            for f in faults:
                practice("off", f, port)
    sys.exit(1 if bad else 0)


main()
