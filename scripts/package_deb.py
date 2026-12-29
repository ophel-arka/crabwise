"""Build installable amd64 packages from the two verified Linux archives."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tarfile
import tempfile
import tomllib

from package_cli import DIST, GUI_ROOT, ROOT, publish, sha, smoke

LOCAL_CONTACT = "Crabwise <maintainer@crabwise.invalid>"


def command(*args, **kwargs):
    return sp.check_output(args, text=True, **kwargs).strip()


def deb_version(number):
    # A prerelease must sort before the final release, including for APT upgrades.
    version = number.replace("-", "~", 1) + "-1"
    sp.run(["dpkg", "--validate-version", version], check=True)
    return version


def portable(number, desktop):
    edition = "desktop" if desktop else "cli"
    archive = DIST / f"crabwise-{edition}-{number}-x86_64-unknown-linux-gnu.tar.gz"
    checksum = Path(str(archive) + ".sha256").read_text(encoding="ascii").strip()
    if checksum != f"{sha(archive.read_bytes())}  {archive.name}":
        raise ValueError(f"Bad checksum for {archive.name}")

    required = {"LICENSE", "crabwise-cli", "licenses/NOTICE.txt", "licenses/COPYRIGHT-library.html"}
    if desktop:
        required.add("crabwise")
    files = {}
    with tarfile.open(archive, "r:gz") as tar:
        for entry in tar:
            name = entry.name
            source = re.fullmatch(r"licenses/[a-zA-Z0-9_+.-]+\.tar\.gz", name)
            if (not entry.isfile() or name in files or (name not in required and not source)):
                raise ValueError(f"Unexpected archive member: {name}")
            files[name] = tar.extractfile(entry).read()
    if not required.issubset(files) or files["LICENSE"] != (ROOT / "LICENSE").read_bytes():
        raise ValueError(f"Missing files or wrong license in {archive.name}")
    return files


def install_tree(tree, files, name, desktop):
    def write(path, data, mode=0o644):
        dest = tree / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
        dest.chmod(mode)
        return dest

    programs = [write("usr/bin/crabwise-cli", files["crabwise-cli"], 0o755)]
    docs = Path("usr/share/doc") / name
    write(docs / "copyright", files["LICENSE"] + b"\n" + files["licenses/NOTICE.txt"])
    for path, data in files.items():
        if path.startswith("licenses/") and path != "licenses/NOTICE.txt":
            write(docs / Path(path).name, data)

    if desktop:
        # The GUI finds notices beside the resolved executable, even via /usr/bin.
        programs.append(write("usr/lib/crabwise/crabwise", files["crabwise"], 0o755))
        (tree / "usr/bin/crabwise").symlink_to("../lib/crabwise/crabwise")
        (tree / "usr/lib/crabwise/licenses").symlink_to("../../share/doc/crabwise")
        (tree / docs / "NOTICE.txt").symlink_to("copyright")
        write("usr/share/icons/hicolor/scalable/apps/crabwise.svg",
              (GUI_ROOT / "assets/crabwise.svg").read_bytes())
        launcher = write("usr/share/applications/crabwise.desktop",
                         (ROOT / "packaging/crabwise.desktop").read_bytes())
        sp.run(["desktop-file-validate", launcher], check=True)

    for folder in [tree, *tree.rglob("*")]:
        if not folder.is_symlink() and folder.is_dir():
            folder.chmod(0o755)
    return programs


def control(tree, programs, name, version, maintainer, desktop):
    # dpkg-shlibdeps uses the distribution's symbol tables for ABI requirements.
    paths = sorted(tree.rglob("*"))
    meta = tree / "DEBIAN"
    meta.mkdir(mode=0o755)
    work = tree.parent.parent
    (work / "debian/control").write_text("Source: crabwise\nSection: devel\n")
    deps = command("dpkg-shlibdeps", "-O", *(str(p.relative_to(work)) for p in programs), cwd=work)
    if not deps.startswith("shlibs:Depends="):
        raise ValueError(f"Unexpected dependency output: {deps}")
    depends = deps.removeprefix("shlibs:Depends=")
    fields = [f"Package: {name}", f"Version: {version}", "Architecture: amd64",
              "Section: devel", "Priority: optional", f"Maintainer: {maintainer}"]
    if desktop:
        # The graphics backend opens these libraries at runtime.
        depends += ", libvulkan1, libegl1, xdg-utils"
        fields += ["Recommends: mesa-vulkan-drivers | vulkan-icd, libgl1-mesa-dri, "
                   "fonts-dejavu-core, xdg-desktop-portal, "
                   "xdg-desktop-portal-gtk | xdg-desktop-portal-backend",
                   f"Provides: crabwise-cli (= {version})",
                   "Conflicts: crabwise-cli", "Replaces: crabwise-cli"]
    size = sum(1 if p.is_dir() else (p.lstat().st_size + 1023) // 1024 for p in paths)
    fields += [f"Depends: {depends}", f"Installed-Size: {size}",
               "Description: file comparison and three-way merge " +
               ("for the desktop and terminal" if desktop else "for the terminal"),
               " Compare files, folders, binary data and tables. Review text differences",
               " and merge two revisions of a file against a common ancestor."]
    (meta / "control").write_text("\n".join(fields) + "\n", encoding="utf-8")
    # Standard dpkg integrity metadata for regular files, excluding symlinks.
    with (meta / "md5sums").open("w", encoding="ascii") as sums:
        for p in paths:
            if not p.is_symlink() and p.is_file():
                digest = hashlib.md5(p.read_bytes(), usedforsecurity=False).hexdigest()
                sums.write(f"{digest}  {p.relative_to(tree)}\n")


def build(number, version, maintainer, desktop, files, destination):
    name = "crabwise" if desktop else "crabwise-cli"
    artifact = destination / f"{name}_{version}_amd64.deb"
    with tempfile.TemporaryDirectory() as work, tempfile.TemporaryDirectory(dir=destination) as output:
        tree = Path(work) / "debian" / name
        programs = install_tree(tree, files, name, desktop)
        control(tree, programs, name, version, maintainer, desktop)
        candidate = Path(output) / artifact.name
        env = dict(os.environ)
        env.setdefault("SOURCE_DATE_EPOCH", "0")
        sp.run(["dpkg-deb", "--root-owner-group", "--threads-max=1", "-Zxz", "-z6",
                "--build", tree, candidate], env=env, check=True)
        extracted = Path(work) / "extracted"
        sp.run(["dpkg-deb", "--extract", candidate, extracted], check=True)
        sp.run(["md5sum", "--check", "--strict", "--quiet", tree / "DEBIAN/md5sums"],
               cwd=extracted, check=True)
        for file in files.keys() & {"crabwise", "crabwise-cli"}:
            if (extracted / "usr/bin" / file).read_bytes() != files[file]:
                raise ValueError(f"Binary mismatch: {file}")
        if desktop:
            exe = (extracted / "usr/bin/crabwise").resolve(strict=True)
            notice = exe.parent / "licenses/NOTICE.txt"
            if not notice.read_bytes().endswith(files["licenses/NOTICE.txt"]):
                raise ValueError("The installed GUI cannot find its notices")
        smoke(extracted / "usr/bin", number, desktop)
        publish(candidate, artifact)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--maintainer", help="Public contact in Name <email> format",
                        default=os.environ.get("CRABWISE_DEB_MAINTAINER") or LOCAL_CONTACT)
    args = parser.parse_args()
    if not re.fullmatch(r"[^<>\r\n]+ <[^<>\s@]+@[^<>\s@]+>", args.maintainer):
        parser.error("Expected a single maintainer in Name <email> format")
    destination = DIST
    domain = args.maintainer.rsplit("@", 1)[1][:-1].lower().rstrip(".")
    if domain == "invalid" or domain.endswith(".invalid") or domain == "users.noreply.github.com":
        destination = DIST.parent / "deb-test"
        print("Test packages go to target/deb-test. Set CRABWISE_DEB_MAINTAINER to a public "
              "contact before distribution.", file=sys.stderr)
    if command("dpkg", "--print-architecture") != "amd64":
        parser.error("Build on amd64 Debian or Ubuntu")
    with (ROOT / "Cargo.toml").open("rb") as stream:
        number = tomllib.load(stream)["workspace"]["package"]["version"]
    version = deb_version(number)
    cli, desktop = portable(number, False), portable(number, True)
    if cli["crabwise-cli"] != desktop["crabwise-cli"]:
        raise ValueError("CLI binaries in the two portable archives differ")
    destination.mkdir(parents=True, exist_ok=True)
    build(number, version, args.maintainer, False, cli, destination)
    build(number, version, args.maintainer, True, desktop, destination)


if __name__ == "__main__":
    main()
