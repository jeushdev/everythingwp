#!/usr/bin/env python3
"""Signs in to the practice WordPress the way a person does, and checks what happened there.

    python3 practice/login.py 8082

The facts have to agree with the site itself, and the application password has to be gone after.
With a password store at hand, saving a password is tried too:

    dbus-run-session -- sh -c 'echo practice | gnome-keyring-daemon --unlock; python3 practice/login.py 8082 --save'
"""
import json, os, pty, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

import truth


def typed(command, env, answers):
    """Runs a command in a terminal and types each answer when its question shows."""
    pid, screen = pty.fork()
    if pid == 0:
        os.execvpe(command[0], command, env)
    shown, answers = "", list(answers)
    while True:
        try:
            shown += os.read(screen, 4096).decode(errors="replace")
        except OSError:  # The program has ended.
            break
        if answers and answers[0][0] in shown:
            time.sleep(0.3)
            os.write(screen, answers.pop(0)[1].encode() + b"\r")
        elif not answers and shown.rstrip().endswith("Your WordPress username:"):
            os.write(screen, b"\r")  # A question nobody expected. An empty answer ends it.
    return os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]), shown


def main():
    port = int(sys.argv[1])
    # The practice site answers over HTTPS a thousand ports higher.
    base, site = f"https://127.0.0.1:{port + 1000}", f"{truth.LAB}/site-{port}/www"

    def wp(*args):
        command = ["php", f"{truth.LAB}/wp-cli.phar", "--allow-root", f"--path={site}", *args]
        return subprocess.run(command, check=True, capture_output=True, text=True).stdout.strip()

    def left():
        return len(json.loads(wp("user", "application-password", "list", "practice", "--format=json")))

    real = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/?practice_truth=1", timeout=60))
    secret = wp("user", "application-password", "create", "practice", "everythingwp", "--porcelain")
    signing_in = [("Your WordPress username:", "practice"), ("The application password", secret)]
    wrong = []
    with tempfile.TemporaryDirectory() as tmp:
        env = {**os.environ, "SSL_CERT_FILE": f"{truth.LAB}/cert.pem", "EVERYTHINGWP_HOME": tmp, "PATH": "/nowhere"}
        out = Path(tmp, "facts.json")

        def login(*more, answers=()):
            out.unlink(missing_ok=True)
            code, shown = typed([truth.PROGRAM, "login", base, "--allow-private", "--out", str(out), *more], env, answers)
            if secret in shown:
                wrong.append("the password was shown")
            return code, shown

        if "--save" in sys.argv:
            code, shown = login("--save", answers=[*signing_in, ("Save it anyway?", "yes")])
            if code != 0 or left() != 1:
                wrong.append(f"saving failed: {shown}")
            code, shown = login()
            if code != 0 or "username" in shown or left() != 1:
                wrong.append(f"the saved password wasn't used: {shown}")
            login("--forget")
            code, shown = login()
            if "Your WordPress username:" not in shown:
                wrong.append(f"the saved password wasn't forgotten: {shown}")
        # Used once, this one has to delete itself from the site.
        code, shown = login(answers=signing_in)
        if code != 0 or not out.exists():
            sys.exit("\n".join([*wrong, f"The login failed: {shown}"]))
        saved = out.read_text()
    facts = json.loads(saved)["facts"]["facts"]
    known = [k for k in real if k in facts]
    wrong += [f"{k} is {facts[k]['value']}, but really {real[k]}" for k in known if not truth.same(k, facts[k]["value"], real[k])]
    if len(known) < 5:
        wrong.append(f"only {len(known)} facts to compare")
    if secret in saved:
        wrong.append("the password is in the facts file")
    if left():
        wrong.append(f"{left()} application passwords are still on the site")
    print("BAD " if wrong else "ok  ", "WordPress login", f"({len(known)} facts)", *wrong, sep="  ")
    print("       not compared:", ", ".join(k for k in facts if k not in real))
    sys.exit(1 if wrong else 0)


if __name__ == "__main__":
    main()
