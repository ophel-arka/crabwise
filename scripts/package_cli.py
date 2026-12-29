"""Build portable CLI or desktop archives, or the optional resources ZIP."""
import argparse
import gzip
import io
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "target/dist"
WINDOWS = os.name == "nt"
CLI = "crabwise-cli.exe" if WINDOWS else "crabwise-cli"
GUI = "crabwise.exe" if WINDOWS else "crabwise"
GUI_ROOT = ROOT / "crates/crabwise-gui"
NOTICES = ROOT / "scripts/notices"
PROJECT_LICENSE = "MIT"


def run(*cmd):
    return subprocess.check_output(cmd, cwd=ROOT, encoding="utf-8").strip()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def dependencies(metadata, cli):
    """Use only the resolved tree for this target and omit test-only dependencies."""
    packages = {p["id"]: p for p in metadata["packages"]}
    graph = {n["id"]: n["deps"] for n in metadata["resolve"]["nodes"]}
    queue, seen = [cli["id"]], set()
    while queue:
        key = queue.pop()
        if key in seen:
            continue
        seen.add(key)
        package = packages[key]
        if package["source"]:
            yield package
        for edge in graph[key]:
            if any(k["kind"] != "dev" for k in edge["dep_kinds"]):
                queue.append(edge["pkg"])


def locked_packages(desktop):
    checksums = {}
    roots = [ROOT, GUI_ROOT] if desktop else [ROOT]
    for folder in roots:
        with (folder / "Cargo.lock").open("rb") as stream:
            packages = tomllib.load(stream)["package"]
        for p in packages:
            if "source" not in p:
                continue
            key = p["name"], p["version"], p["source"]
            if checksums.setdefault(key, p["checksum"]) != p["checksum"]:
                raise ValueError(f"Different checksums for {key}")
    return checksums


def bundled_source(base, name, checksum):
    """Include the original crates.io source, not a local working directory."""
    cache = base.parents[2] / "cache" / base.parent.name
    data = (cache / f"{name}.crate").read_bytes()
    if sha(data) != checksum:
        raise ValueError(f"Source archive does not match Cargo.lock for {name}")
    return data


def notices(packages, desktop):
    files = {}
    checksums = locked_packages(desktop)
    rust = Path(run("rustc", "--print", "sysroot")) / "share/doc/rust"
    for path in (rust / "licenses").glob("*.txt"):
        files[f"licenses/rust/{path.name}"] = path.read_bytes()
    files["licenses/rust/COPYRIGHT-library.html"] = (rust / "COPYRIGHT-library.html").read_bytes()
    manifest = {}
    data_notices = {"encoding_rs": "LICENSE-WHATWG", "unicode-ident": "LICENSE-UNICODE"}
    for package in packages.values():
        base = Path(package["manifest_path"]).parent
        name = f'{package["name"]}-{package["version"]}'
        if name in manifest:
            raise ValueError(f"Ambiguous source for {name}")
        checksum = checksums[package["name"], package["version"], package["source"]]
        manifest[name] = {k: package[k] for k in ("authors", "repository", "license", "source")}
        manifest[name]["sha256"] = checksum
        if package["license"] == "MPL-2.0":
            archive = f"{name}/{name}.tar.gz"
            files[f"licenses/{archive}"] = bundled_source(base, name, checksum)
            manifest[name]["source_archive"] = archive
        found = [p for p in base.iterdir() if p.is_file() and p.name.lower().startswith(
            ("license", "licence", "unlicense", "copyright", "notice", "copying"))]
        if package["license_file"]:
            found.append(base / package["license_file"])
        if not found:
            # Several workspace members ship their license only in the upstream root.
            extra = NOTICES / (name.replace("zed-xim-ctext-", "zed-xim-")
                               .replace("zed-xim-parser-", "zed-xim-") + ".txt")
            if extra.is_file():
                found.append(extra)
            elif "Apache-2.0" in (package["license"] or ""):
                found.append(rust / "licenses/Apache-2.0.txt")
            elif name == "seahash-4.1.0" and package["license"] == "MIT":
                # This crate supplies the SPDX identifier and authors in Cargo.toml.
                text = (rust / "licenses/MIT.txt").read_text(encoding="utf-8")
                files[f"licenses/{name}/MIT.txt"] = text.replace(
                    "Copyright (c) <year> <copyright holders>",
                    "Authors (Cargo.toml): " + ", ".join(package["authors"])).encode()
            else:
                raise ValueError(f"No notices in {name}")
        for path in found:
            files[f"licenses/{name}/{path.name}"] = path.read_bytes()
        manifest[name]["notices"] = sorted({path.name for path in found}) or ["MIT.txt"]
        required = data_notices.get(package["name"])
        if required and required not in manifest[name]["notices"]:
            raise ValueError(f"Missing additional data license for {name}")
    return compact_notices(files, manifest)


def compact_notices(files, manifest):
    """Keep the original bytes of each distinct notice and index every use."""
    output = {"licenses/COPYRIGHT-library.html": files["licenses/rust/COPYRIGHT-library.html"]}
    index = ["Crabwise · Third-party notices", "",
             "Rust standard library · COPYRIGHT-library.html"]
    texts = {}

    def reference(path):
        data = files[path]
        if not data.strip():
            raise ValueError(f"Empty notice: {path}")
        data.decode("utf-8")  # Do not silently drop non-text or invalid notices.
        number = texts.setdefault(data, len(texts) + 1)
        index.append(f"  [{number}] {Path(path).name}")

    for path in sorted(files):
        if path.startswith("licenses/rust/") and path.endswith(".txt"):
            reference(path)
    for name, info in sorted(manifest.items()):
        index.extend(("", f"{name} · {info['license'] or 'see notices below'}"))
        if info["authors"]:
            index.append(", ".join(info["authors"]))
        if info["repository"]:
            index.append(info["repository"])
        if not info["notices"]:
            raise ValueError(f"Missing notices for {name}")
        for notice in info["notices"]:
            reference(f"licenses/{name}/{notice}")
        if "source_archive" in info:
            source = files["licenses/" + info["source_archive"]]
            if sha(source) != info["sha256"]:
                raise ValueError(f"Missing or invalid source for {name}")
            filename = f"{name}.tar.gz"
            index.append(f"  Unmodified MPL-2.0 source · {filename}")
            output["licenses/" + filename] = source

    chunks = ["\n".join(index).encode()]
    for data, number in texts.items():
        chunks.extend((f"\n\n=== [{number}] ===\n\n".encode(), data))
    output["licenses/NOTICE.txt"] = b"".join(chunks) + b"\n"
    return output


def smoke(folder, number, desktop):
    # Start with no SDK, user config, Cargo or inherited library search paths.
    env = {key: os.environ[key] for key in ("SystemRoot", "WINDIR", "TEMP", "TMP", "LANG")
           if key in os.environ}
    env["PATH"] = str(Path(env["SystemRoot"]) / "System32") if WINDOWS else "/usr/bin:/bin"
    env["HOME"] = env["APPDATA"] = env["XDG_CONFIG_HOME"] = str(folder)

    def check(code, *args, program=CLI):
        p = subprocess.run([folder / program, *args], cwd=folder, capture_output=True,
                           timeout=15, env=env)
        if p.returncode != code:
            raise RuntimeError(f"{program} {args[0]} returned {p.returncode}: {p.stderr[:120]!r}")
        return p

    for name in ([CLI, GUI] if desktop else [CLI]):
        version = check(0, "--version", program=name).stdout.decode().strip()
        if version != f"{Path(name).stem} {number}":
            raise ValueError(f"Unexpected version for {name}: {version}")
        if f"Usage: {name} " not in check(0, "--help", program=name).stdout.decode():
            raise ValueError(f"Unexpected help for {name}")
    # Input data lives outside the extracted installation.
    check(1, "compare", ROOT / "fixtures/q01-left.txt", ROOT / "fixtures/q01-right.txt")


def native_package(manifest, name, target):
    metadata = json.loads(run("cargo", "metadata", "--locked", "--offline", "--format-version",
                              "1", "--filter-platform", target, "--manifest-path", manifest))
    for local in metadata["packages"]:
        if (not local["source"] and local["name"].startswith("crabwise-")
                and local["license"] != PROJECT_LICENSE):
            raise ValueError(f"Review the license of {local['name']} before packaging")
    package = next(p for p in metadata["packages"] if p["name"] == name)
    return package["version"], {p["id"]: p for p in dependencies(metadata, package)}


def archive_files(candidate, files, staging):
    if candidate.suffix == ".zip":
        with zipfile.ZipFile(candidate, "w") as archive:
            for path, data in sorted(files.items()):
                entry = zipfile.ZipInfo(path)
                entry.create_system = 0
                archive.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED)
        with zipfile.ZipFile(candidate) as archive:
            archive.extractall(staging)
    else:
        with candidate.open("wb") as stream, gzip.GzipFile(
                filename="", mode="wb", fileobj=stream, mtime=0) as compressed, tarfile.open(
                mode="w", fileobj=compressed) as archive:
            for path, data in sorted(files.items()):
                entry = tarfile.TarInfo(path)
                entry.size = len(data)
                entry.mode = 0o755 if path in ("crabwise-cli", "crabwise") else 0o644
                archive.addfile(entry, io.BytesIO(data))
        with tarfile.open(candidate) as archive:
            archive.extractall(staging, filter="data")


def release_binary(manifest, target, program):
    """Use a separate build tree so packaging never replaces the developer's running CLI."""
    if target == "x86_64-pc-windows-gnu":
        # The legacy GNU development build needs the custom linker in gui.ps1.
        return (manifest.parent / "target/release" / program).read_bytes()
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    prefixes = {ROOT: "crabwise", cargo_home: "cargo"}
    flags = [f"--remap-path-prefix={src}={dest}" for src, dest in prefixes.items()]
    config = f"target.{target}.rustflags={json.dumps(flags, ensure_ascii=False)}"
    build = ROOT / "target/package-build" / target
    subprocess.run(["cargo", "build", "--release", "--locked", "--offline",
                    "--manifest-path", manifest, "--target-dir", build, "--config", config],
                   cwd=ROOT, check=True)
    data = (build / "release" / program).read_bytes()
    for path in (*prefixes, Path.home()):
        for value in {str(path), path.as_posix()}:
            if any(value.encode(enc) in data for enc in ("utf-8", "utf-16-le")):
                raise ValueError(f"{program} contains an absolute build path. Check rustflags.")
    return data


def extras():
    """Package only the public guides, their examples and optional tools."""
    paths = ["examples/README.md", "examples/locales/fr/locale.ftl",
             "examples/grammars/notes.json", "examples/grammars/java-text-blocks.json",
             "examples/diff/before/orders.py", "examples/diff/after/orders.py",
             "examples/merge/base.py", "examples/merge/store.py", "examples/merge/online.py",
             "fixtures/contracts/comparison-v1.json", "fixtures/contracts/merge-v1.json",
             "fixtures/g01-left.cpp", "fixtures/g01-right.cpp", "fixtures/p04-left.java",
             "fixtures/p04-right.java", "fixtures/t10-left.csv", "fixtures/t10-right.tsv",
             "fixtures/encoding-1252.txt", "fixtures/encoding-utf8.txt",
             "fixtures/q01-left.txt", "fixtures/q01-right.txt", "fixtures/m09-base.txt",
             "fixtures/m09-left.txt", "fixtures/m09-right.txt"]
    files = {path: (ROOT / path).read_bytes() for path in paths}
    for name in ("guide.md", "cli-v1.md", "encodings.md", "grammars.md", "translations.md",
                 "report-v1.schema.json", "table-v1.schema.json", "hex-v1.schema.json", "folders-v1.schema.json"):
        files[f"docs/{name}"] = (ROOT / "docs" / name).read_bytes()
    for path in (GUI_ROOT / "locales/en").glob("*.ftl"):
        files[f"examples/locales/en/{path.name}"] = path.read_bytes()
    for name in ("crabwise-git.sh", "Test-Crabwise.ps1"):
        files[name] = (ROOT / "scripts" / name).read_bytes()
    files["EXTRAS.txt"] = (
        "Crabwise · Optional resources\n\n"
        "Read docs/guide.md to get started. The files in examples and fixtures are sample inputs.\n"
        "For Git integration, use crabwise-git.sh with the installed desktop or copy it next to the portable executable.\n"
        "For the Windows desktop test, extract these resources next to the executables.\n"
    ).encode() + b"\n" + (ROOT / "LICENSE").read_bytes()
    return files


def package(artifact, files, verify=None):
    """Publish only after a round trip through the native archive format."""
    artifact.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=artifact.parent) as temp, tempfile.TemporaryDirectory() as work:
        staging = Path(work)
        candidate = Path(temp) / artifact.name
        archive_files(candidate, files, staging)
        for path, data in files.items():
            if (staging / path).read_bytes() != data:
                raise ValueError(f"Corrupt archive member: {path}")
        if verify:
            verify(staging)
        publish(candidate, artifact)


def publish(candidate, artifact):
    """Publish a verified package and the corresponding SHA-256 file."""
    checksum = sha(candidate.read_bytes())
    candidate.replace(artifact)
    artifact.with_name(artifact.name + ".sha256").write_text(
        f"{checksum}  {artifact.name}\n", encoding="ascii", newline="\n")
    print(f"Verified {artifact.name}, SHA-256 {checksum}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--desktop", action="store_true", help="bundle the GUI with the CLI")
    mode.add_argument("--extras", action="store_true", help="build the optional resources ZIP")
    args = parser.parse_args()
    if args.extras:
        version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
        package(DIST / f"crabwise-extras-{version}.zip", extras())
        return

    target = next(s[6:] for s in run("rustc", "-Vv").splitlines() if s.startswith("host: "))
    if target not in ("x86_64-pc-windows-gnu", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"):
        raise ValueError(f"Unsupported packaging target: {target}")
    number, packages = native_package(ROOT / "Cargo.toml", "crabwise-cli", target)
    files = {"LICENSE": (ROOT / "LICENSE").read_bytes(),
             CLI: release_binary(ROOT / "Cargo.toml", target, CLI)}
    if args.desktop:
        gui_number, gui_packages = native_package(GUI_ROOT / "Cargo.toml", "crabwise-gui", target)
        if gui_number != number:
            raise ValueError("Workspace versions differ")
        packages.update(gui_packages)
        files[GUI] = release_binary(GUI_ROOT / "Cargo.toml", target, GUI)
    files.update(notices(packages, args.desktop))
    extension = "zip" if WINDOWS else "tar.gz"
    label = "desktop" if args.desktop else "cli"
    artifact = DIST / f"crabwise-{label}-{number}-{target}.{extension}"
    package(artifact, files, lambda staging: smoke(staging, number, args.desktop))


if __name__ == "__main__":
    main()
