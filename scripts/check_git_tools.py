"""Exercise Git's own merge/diff tools in disposable repositories.

Run on Windows from a configured build shell with a release GUI. Native close
tests use that executable. Scripted GPUI actions use the same event loop in a
test-only binary. No input is sent to the desktop or to the user's windows.
"""
import argparse
import json
import os
from pathlib import Path
import shlex
import subprocess as sp
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
GUI = ROOT / "crates/crabwise-gui"
FILE = "café with spaces.txt"
BASE = b"a\nb\nc\nd\ne\nf\ng\n"
LEFT = b"A\nb\nc\nd\ne\nf\ng\n"
RIGHT = b"a\nb\nc\nd\ne\nf\nG\n"
MERGED = b"A\nb\nc\nd\ne\nf\nG\n"
CONFLICT = b"other\nb\nc\nd\ne\nf\ng\n"


def driver():
    result = sp.check_output([
        "cargo", "test", "--release", "--frozen", "--manifest-path", GUI / "Cargo.toml",
        "--bin", "crabwise", "--no-run", "--message-format=json",
    ], cwd=ROOT)
    return next(row["executable"] for row in map(json.loads, result.splitlines())
                if row.get("executable") and row["target"]["name"] == "crabwise")


def launch(args):
    action = os.environ["CRABWISE_TEST_GIT_ACTION"]
    gui = os.environ["CW_TEST_GUI"]
    if action in ("close", "legacy", "diff", "missing"):
        if action == "missing":
            args[args.index("--base") + 1] = "missing-base.txt"
        with sp.Popen([gui, *args]) as process:
            try:
                # Close only the child process launched for this invocation.
                sp.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", f"""
                    $p = Get-Process -Id {process.pid}
                    for ($i=0; $i -lt 150; $i++) {{
                        Start-Sleep -Milliseconds 100
                        $p.Refresh()
                        if ($p.HasExited) {{exit 1}}
                        if ($p.MainWindowHandle -ne 0 -and $p.Responding) {{
                            Start-Sleep -Milliseconds 900
                            if ($p.CloseMainWindow()) {{exit 0}}
                        }}
                    }}
                    exit 1
                """], check=True, timeout=22)
                status = process.wait(timeout=10)
            finally:
                if process.poll() is None:
                    process.kill()
    else:
        env = dict(os.environ, CRABWISE_TEST_GIT_ARGS=json.dumps([gui, *args]))
        status = sp.run([env["CW_TEST_DRIVER"], "--ignored", "--exact",
                         "merge_view::git_test::git_process", "--nocapture"],
                        env=env, timeout=30).returncode
    Path("status.txt").write_text(str(status), encoding="ascii")
    return status


def check(root, action, gui, test, expected, *, base=BASE, right=RIGHT, output=None):
    repo = root / action
    repo.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(HOME=str(root), USERPROFILE=str(root), APPDATA=str(root), LOCALAPPDATA=str(root),
               XDG_CONFIG_HOME=str(root), TEMP=str(root), TMP=str(root), GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL=str(root / "empty-config"), GIT_TERMINAL_PROMPT="0",
               CRABWISE_TEST_GIT_ACTION=action, CW_TEST_GUI=str(gui), CW_TEST_DRIVER=test)

    def git(*args, data=b"", expect=0):
        proc = sp.run(["git", *args], cwd=repo, env=env, capture_output=True, input=data, timeout=55)
        if proc.returncode != expect:
            raise RuntimeError(f"{action}: {args[0]} returned {proc.returncode}, expected {expect}"
                               f"\n{proc.stdout[-600:]}\n{proc.stderr[-1200:]}")
        return proc.stdout

    git("init", "--quiet", "--initial-branch=main")
    git("config", "--local", "core.autocrlf", "false")
    git("config", "--local", "core.quotePath", "false")
    launcher = shlex.join([Path(sys.executable).as_posix(), Path(__file__).resolve().as_posix(),
                           "--launch"])
    target = repo / FILE
    status = repo / "status.txt"
    if action == "diff":
        target.write_bytes(BASE)
        git("add", "--", FILE)
        target.write_bytes(LEFT)
        before = git("ls-files", "-s")
        git("-c", f'difftool.cw.cmd={launcher} "$LOCAL" "$REMOTE"',
            "difftool", "--tool=cw", "--no-prompt", "--", FILE)
        assert before == git("ls-files", "-s") and target.read_bytes() == LEFT
    else:
        # Construct the three conflict stages without touching branch history.
        stages = []
        for i, contents in enumerate((base, LEFT, right), 1):
            if contents is not None:
                key = git("hash-object", "-w", "--stdin", data=contents).strip().decode()
                stages.append(f"100644 {key} {i}\t{FILE}\n")
        git("update-index", "--index-info", data="".join(stages).encode())
        original = (LEFT if right is None else
                    b"<<<<<<< HEAD\n" + LEFT + b"=======\n" + right + b">>>>>>> topic\n")
        if action == "identical":
            original = MERGED
        target.write_bytes(original)
        before = git("ls-files", "-u")
        assert len(before.splitlines()) == len(stages)
        flag = "--merge" if action == "legacy" else "--git-mergetool"
        cmd = f'{launcher} {flag} --base "$BASE" "$LOCAL" "$REMOTE" -o "$MERGED"'
        git("-c", f"mergetool.cw.cmd={cmd}", "-c", "mergetool.cw.trustExitCode=true",
            "-c", "mergetool.writeToTemp=true", "mergetool", "--tool=cw",
            "--no-prompt", "--", FILE, data=b"a\n" if right is None else b"",
            expect=1 if expected != 0 else 0)
        if expected != 0:
            assert before == git("ls-files", "-u"), f"{action}: conflict staged"
            assert target.read_bytes() == original, f"{action}: working file changed"
        else:
            assert not git("ls-files", "-u") and git("show", ":" + FILE) == output
            assert target.read_bytes() == output
        if action in ("copy", "copy-save"):
            assert (repo / "copy.txt").read_bytes() == MERGED
        if action == "markers":
            assert b"<<<<<<<" in (repo / "copy.txt").read_bytes()
    if expected is None:
        assert not status.exists(), "Git should handle modify/delete before opening the GUI"
    else:
        assert status.read_text().strip() == str(expected), f"{action}: unexpected GUI exit code"
    print(f"PASS {action}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gui", type=Path, default=GUI / "target/release/crabwise.exe")
    parser.add_argument("--release-only", action="store_true", help="skip test-only GPUI actions")
    args = parser.parse_args()
    if not __debug__ or os.name != "nt":
        parser.error("Use Python on Windows with assertions enabled")
    gui = args.gui.resolve(strict=True)
    test = "" if args.release_only else driver()
    with tempfile.TemporaryDirectory(prefix="crabwise git ") as tmp:
        def run(action, code, **kwargs):
            check(Path(tmp), action, gui, test, code, **kwargs)

        run("close", 1)
        run("legacy", 1)
        run("missing", 2)
        run("diff", 0)
        run("deleted", None, right=None)
        if test:
            run("save", 0, output=MERGED)
            run("identical", 0, output=MERGED)
            run("left", 0, base=None, right=CONFLICT, output=LEFT)
            run("discard", 1, right=CONFLICT)
            run("cancel-save", 1)
            run("copy", 1)
            run("copy-save", 0, output=MERGED)
            run("markers", 1, right=CONFLICT)
            run("edit-after-save", 1)
            run("reload", 1)
            run("write-error", 2)
            run("external-change", 2)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--launch"]:
        sys.exit(launch(sys.argv[2:]))
    main()
