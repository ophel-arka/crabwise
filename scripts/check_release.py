"""Verify the standalone packages, then exercise the optional resources."""
import argparse
from contextlib import closing
import json
import os
import posixpath
import re
from pathlib import Path
import shutil
import subprocess as sp
import tarfile
import tempfile
import time
import tomllib
import zipfile

from package_cli import CLI, DIST, GUI, GUI_ROOT, ROOT, WINDOWS, extras, native_package, notices, sha


def require(ok, message):
    if not ok:
        raise ValueError(message)


def unpack(path, destination):
    expected = Path(str(path) + ".sha256").read_text(encoding="ascii").strip()
    require(expected == f"{sha(path.read_bytes())}  {path.name}", f"Bad checksum for {path.name}")
    destination.mkdir()
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            archive.extractall(destination)
    else:
        with tarfile.open(path) as archive:
            archive.extractall(destination, filter="data")
    return {f.relative_to(destination).as_posix(): f for f in destination.rglob("*") if f.is_file()}


def check_extras(folder, version):
    files = unpack(DIST / f"crabwise-extras-{version}.zip", folder)
    expected = extras()
    require(set(files) == set(expected), "Unexpected extras layout")
    for path, file in files.items():
        require(file.read_bytes() == expected[path], f"Wrong content for {path}")
        if file.suffix == ".md":
            for link in re.findall(r"\]\(([^)#]+)", file.read_text(encoding="utf-8")):
                if not link.startswith(("http://", "https://")):
                    dest = posixpath.normpath(posixpath.join(posixpath.dirname(path), link))
                    require(dest in files, f"Missing document link in {path}: {link}")
    return files


def check_install(folder, version, target, desktop, env):
    edition = "desktop" if desktop else "cli"
    suffix = "zip" if WINDOWS else "tar.gz"
    files = unpack(DIST / f"crabwise-{edition}-{version}-{target}.{suffix}", folder)
    number, packages = native_package(ROOT / "Cargo.toml", "crabwise-cli", target)
    require(number == version, "CLI version mismatch")
    programs = {CLI}
    if desktop:
        gui_number, ui = native_package(GUI_ROOT / "Cargo.toml", "crabwise-gui", target)
        require(gui_number == version, "GUI version mismatch")
        packages.update(ui)
        programs.add(GUI)
    required = notices(packages, desktop)
    required["LICENSE"] = (ROOT / "LICENSE").read_bytes()
    require(required["LICENSE"].startswith(b"MIT License\n"), "Project license")
    require(set(files) == set(required) | programs, f"Unexpected layout in {edition}")
    for path, content in required.items():
        require(files[path].read_bytes() == content, f"Unexpected content for {path}")
    for name in programs:
        require(run(folder, env, folder / name, "--version").decode().strip() ==
                f"{Path(name).stem} {version}", f"Wrong version for {name}")
    # Prove the native archive works with no sample data or helper files installed.
    left, right = folder.parent / "a.txt", folder.parent / "b.txt"
    left.write_bytes(b"before\n")
    right.write_bytes(b"after\n")
    run(folder, env, folder / CLI, "compare", left, right, code=1)
    require(files.keys() == {f.relative_to(folder).as_posix()
                             for f in folder.rglob("*") if f.is_file()}, "Unexpected output")
    print(f"{edition}: standalone launch, {len(files)} files and {len(packages)} dependencies verified")


def check_examples(folder, env, desktop):
    def check(code, *args, program=CLI):
        result = sp.run([folder / program, *args], cwd=folder, capture_output=True,
                        timeout=15, env=env)
        require(result.returncode == code,
                f"{program} {args[0]} returned {result.returncode}: {result.stderr[:120]!r}")
        return result

    pair = ["fixtures/q01-left.txt", "fixtures/q01-right.txt"]
    if desktop:
        # A stale script must fail quickly, including on a headless CI runner.
        for args in (["diff", *pair], ["merge", "--base", *pair, "result"], ["profiles"]):
            rejected = check(2, *args, program=GUI)
            if rejected.stdout or b"crabwise-cli" not in rejected.stderr:
                raise ValueError(f"Missing migration hint for {args[0]}")
    check(1, "compare", *pair)
    check(1, "compare", "examples/diff/before/orders.py", "examples/diff/after/orders.py")
    check(1, "diff", "--format", "json", "fixtures/g01-left.cpp", "fixtures/g01-right.cpp")
    check(1, "diff", "--grammar", "examples/grammars/java-text-blocks.json",
          "fixtures/p04-left.java", "fixtures/p04-right.java")
    cart = check(1, "merge", "--base", "examples/merge/base.py", "examples/merge/store.py",
                 "examples/merge/online.py", "--format", "json", "-o", "cart.txt")
    if json.loads(cart.stderr)["unresolved"] != 3 or (folder / "cart.txt").exists():
        raise ValueError("Unexpected merge example")
    prices = ["fixtures/encoding-1252.txt", "fixtures/encoding-utf8.txt"]
    check(2, "diff", *prices)
    decoded = json.loads(check(1, "diff", *prices, "--left-encoding", "windows-1252",
                               "--format", "json").stdout)
    if decoded["left"]["lines"][1]["text"] != "Price 12 €":
        raise ValueError("Unexpected Windows-1252 decoding")
    if not json.loads(check(1, "hex", *pair, "--format", "json").stdout)["changes"]:
        raise ValueError("Missing binary differences")
    table = check(1, "table", "fixtures/t10-left.csv", "fixtures/t10-right.tsv", "--key", "id",
                  "--format", "json")
    if json.loads(table.stdout)["ambiguous_rows"] != 3:
        raise ValueError("The duplicate key was not reported")
    check(0, "folders", "fixtures", "fixtures", "--text", "--format", "json")
    comparison = check(1, "diff", "--format", "json", "--diagnostics", "--inline", *pair)
    triple = ["merge", "--base", "fixtures/m09-base.txt", "fixtures/m09-left.txt", "fixtures/m09-right.txt"]
    conflict = check(1, *triple, "--format", "json", "-o", "result.txt")
    if conflict.stdout or (folder / "result.txt").exists():
        raise ValueError("Unexpected output on conflict")
    for kind, raw in [("comparison", comparison.stdout), ("merge", conflict.stderr)]:
        expected = json.loads((folder / f"fixtures/contracts/{kind}-v1.json").read_bytes())
        if json.loads(raw) != expected:
            raise ValueError(f"Unexpected {kind} report")
    check(0, *triple, "--resolve", "1=both", "-o", "result.txt")
    if (folder / "result.txt").read_bytes() != b"a\nX\nZ\nW\nc\n":
        raise ValueError("Wrong merge result")


def run(cwd, env, *args, code=0):
    result = sp.run(args, cwd=cwd, env=env, capture_output=True, timeout=30)
    require(result.returncode == code,
            f"{args[0]} returned {result.returncode} instead of {code}: {result.stderr[-500:]!r}")
    return result.stdout


def check_git(desktop, profile, env):
    git = Path(shutil.which("git")).resolve()
    shell = git.parents[1] / "bin/sh.exe" if WINDOWS else Path("/bin/sh")
    script = (desktop / "crabwise-git.sh").as_posix()
    repo = profile / "repository"
    repo.mkdir()
    env = dict(env, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=str(profile / "global"),
               GIT_TERMINAL_PROMPT="0", PATH=os.environ["PATH"])

    def invoke(*args, code=0):
        return run(repo, env, git, *args, code=code)

    def helper(*args, code=0):
        return run(repo, env, shell, script, *args, code=code)

    invoke("init", "--quiet")
    invoke("config", "diff.tool", "existing")
    invoke("config", "merge.tool", "existing")
    key = "difftool.crabwise-portable.cmd"
    for scope in ("--local", "--global"):
        initial = invoke("config", "--list", "--null")
        helper("preview", scope)
        require(invoke("config", "--list", "--null") == initial, "Preview changed Git configuration")
        helper("enable", scope)
        helper("enable", scope)
        require(invoke("config", scope, "--get-all", key).count(b"\n") == 1, "Duplicate tool")
        require(invoke("config", "--get", "diff.tool").strip() == b"existing", "Default changed")
        merge = invoke("config", "mergetool.crabwise-portable.cmd")
        require(b'--git-mergetool' in merge and b'"$MERGED"' in merge, "Missing Git exit contract")
        # Make Git's shell parse the installed path, including the literal dollar and apostrophe.
        for value in (invoke("config", key), merge):
            exe = value.decode().split(" --", 1)[0]
            result = run(repo, env, shell, "-c", exe + " --version")
            require(result.startswith(b"crabwise "), "Bad executable quoting")
        helper("disable", scope)
        require(invoke("config", "--list", "--null") == initial, "Git settings not restored")
        invoke("config", scope, key, "custom")
        helper("enable", scope, code=2)
        helper("disable", scope, code=2)
        require(invoke("config", scope, key).strip() == b"custom", "Existing tool changed")
        invoke("config", scope, "--unset", key)


def linux_window(program, env, *paths):
    from Xlib import X, display
    from Xlib.protocol.event import ClientMessage

    # Only close windows owned by the child process. Send WM_DELETE_WINDOW directly
    # because some XWayland window managers ignore _NET_CLOSE_WINDOW.
    with sp.Popen([program, *paths], cwd=program.parent, env=env) as proc:
        try:
            for _ in range(150):
                require(proc.poll() is None, f"{program.name} exited before showing a window")
                windows = sp.run(["xdotool", "search", "--all", "--onlyvisible",
                                  "--pid", str(proc.pid), "--name", "^Crabwise$"],
                                 capture_output=True, timeout=5, env=env)
                matches = windows.stdout.splitlines()
                if windows.returncode == 0 and len(matches) == 1:
                    time.sleep(1)
                    with closing(display.Display()) as connection:
                        window = connection.create_resource_object("window", int(matches[0]))
                        atom = connection.intern_atom
                        pid = window.get_full_property(atom("_NET_WM_PID"), X.AnyPropertyType)
                        require(pid and pid.value[0] == proc.pid and proc.poll() is None, "Window owner changed")
                        window.send_event(ClientMessage(
                            window=window, client_type=atom("WM_PROTOCOLS"),
                            data=(32, [atom("WM_DELETE_WINDOW"), X.CurrentTime, 0, 0, 0])))
                        connection.sync()
                    require(proc.wait(timeout=12) == 0, "Window did not close normally")
                    return
                time.sleep(0.1)
            raise RuntimeError(f"No {program.name} window")
        finally:
            if proc.poll() is None:
                proc.kill()


def check_linux_ui(desktop, profile, env):
    require(os.environ.get("DISPLAY"), "Run on X11/XWayland or use check-release-x11.sh")
    for name in ("DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"):
        if name in os.environ:
            env[name] = os.environ[name]
    if (Path.home() / ".Xauthority").is_file():
        env.setdefault("XAUTHORITY", str(Path.home() / ".Xauthority"))
    env.update(XDG_SESSION_TYPE="x11", LP_NUM_THREADS="4")
    settings = profile / "Crabwise/settings.json"
    linux_window(desktop / GUI, env)
    settings.parent.mkdir(exist_ok=True)
    pair = [str(desktop / f"fixtures/q01-{side}.txt") for side in ("left", "right")]
    prefs = dict(dark=True, accent="Blue", font_size=17, language="it", diff_view="unified")
    settings.write_text(json.dumps(dict(prefs, recent_sessions=[pair])))
    grammar = settings.parent / "grammars/notes.json"
    grammar.parent.mkdir(exist_ok=True)
    original = (desktop / "examples/grammars/notes.json").read_bytes()
    grammar.write_bytes(original)
    new = [str(desktop / f"examples/diff/{d}/orders.py") for d in ("before", "after")]
    linux_window(desktop / GUI, env, *new)
    saved = json.loads(settings.read_bytes())
    require(all(saved[k] == v for k, v in prefs.items()) and saved["recent_sessions"][:2] == [new, pair]
            and grammar.read_bytes() == original, "Preferences, grammar or history changed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--window", action="store_true", help="also open the installed desktop")
    args = parser.parse_args()
    target = next(s[6:] for s in sp.check_output(["rustc", "-Vv"], text=True).splitlines() if s.startswith("host: "))
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    with tempfile.TemporaryDirectory(prefix="cw-test-") as temp:
        base = Path(temp)
        profile = base / "profile"
        profile.mkdir()
        env = {k: os.environ[k] for k in ("SystemRoot", "WINDIR", "LANG") if k in os.environ}
        for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME"):
            env[key] = str(profile)
        scratch = profile / "temp"
        scratch.mkdir()
        env["TMPDIR"] = env["TEMP"] = env["TMP"] = str(scratch)
        env["PATH"] = str(Path(env["SystemRoot"]) / "System32") if WINDOWS else "/usr/bin:/bin"
        resources = check_extras(base / "extras", version)
        for edition in ("cli", "desktop"):
            current = base / f"Crabwise user's $test {edition}"
            desktop = edition == "desktop"
            check_install(current, version, target, desktop, env)
            for name, file in resources.items():
                dest = current / name
                require(not dest.exists(), f"Extras conflict with {name}")
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(file, dest)
            check_examples(current, env, desktop)
            if desktop:
                check_git(current, profile, env)
                if WINDOWS:
                    options = [] if args.window else ["-NoWindow"]
                    sp.run([shutil.which("pwsh") or "powershell.exe", "-NoProfile", "-File",
                            current / "Test-Crabwise.ps1", *options], cwd=current, timeout=180, check=True)
                elif args.window:
                    check_linux_ui(current, profile, env)
            before = {p: sha(p.read_bytes()) for p in profile.rglob("*") if p.is_file()}
            shutil.rmtree(current)
            require(all(sha(p.read_bytes()) == h for p, h in before.items()), "Profile lost")
            print(f"{edition}: optional resources and removal verified")


if __name__ == "__main__":
    main()
