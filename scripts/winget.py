"""Prepare WinGet ZIPs or verify the published ZIPs against the native release."""

import argparse
import hashlib
from pathlib import Path
import re
import tarfile
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo


REPO = "https://github.com/nilparra-dev/tonka"
SCHEMA = "1.28.0"
FILES = ("tonka.exe", "LICENSE", "THIRD-PARTY-NOTICES.txt", "skills/tonka/SKILL.md")


def verify(path):
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if digest != Path(f"{path}.sha256").read_text().split()[0]:
        raise ValueError(f"Checksum mismatch: {path}")
    return digest.upper()


def prepare_zip(directory, version, cpu, build):
    base = directory / f"tonka-{version}-{cpu}-pc-windows-msvc"
    source = Path(f"{base}.tar.gz")
    target = Path(f"{base}.zip")
    verify(source)
    with tarfile.open(source, "r:gz") as archive:
        contents = {name: archive.extractfile(name).read() for name in FILES}
    if build:
        with ZipFile(target, "x") as archive:
            for name, data in contents.items():
                info = ZipInfo(name)
                info.create_system = 0
                archive.writestr(info, data, compress_type=ZIP_DEFLATED)
        digest = hashlib.sha256(target.read_bytes()).hexdigest()
        Path(f"{target}.sha256").write_text(f"{digest}  {target.name}\n", newline="\n")
    digest = verify(target)
    with ZipFile(target) as archive:
        if sorted(archive.namelist()) != sorted(FILES) or any(
            archive.read(name) != data for name, data in contents.items()
        ):
            raise ValueError(f"{target} does not match {source}")
    return target.name, digest


def write_manifest(folder, version, kind, suffix, fields):
    path = folder / f"UDYAT.Tonka{suffix}.yaml"
    path.write_text(
        f"# yaml-language-server: $schema=https://aka.ms/winget-manifest.{kind}.{SCHEMA}.schema.json\n\n"
        f"PackageIdentifier: UDYAT.Tonka\nPackageVersion: {version}\n"
        f"{fields.strip()}\nManifestType: {kind}\nManifestVersion: {SCHEMA}\n",
        encoding="utf-8", newline="\n",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("directory", type=Path)
    parser.add_argument("--build", action="store_true", help="Create ZIPs before writing manifests")
    args = parser.parse_args()
    version = args.version
    if not re.fullmatch(r"\d+\.\d+\.\d+(-rc\.\d+)?", version):
        parser.error("Expected a release version such as 0.1.0-rc.1")

    installer = """InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: tonka.exe
  PortableCommandAlias: tonka
Commands:
- tonka
Installers:
"""
    for arch, cpu in (("x64", "x86_64"), ("arm64", "aarch64")):
        name, digest = prepare_zip(args.directory, version, cpu, args.build)
        installer += f"""- Architecture: {arch}
  InstallerUrl: {REPO}/releases/download/v{version}/{name}
  InstallerSha256: {digest}
"""
    folder = args.directory / "manifests/u/UDYAT/Tonka" / version
    folder.mkdir(parents=True, exist_ok=True)
    write_manifest(folder, version, "installer", ".installer", installer)
    write_manifest(folder, version, "version", "", "DefaultLocale: en-US")
    write_manifest(folder, version, "defaultLocale", ".locale.en-US", f"""
PackageLocale: en-US
Publisher: UDYAT
PublisherUrl: https://udyat.dev/
PublisherSupportUrl: {REPO}/issues
Author: Nil Parra
PackageName: Tonka
PackageUrl: https://tonka.udyat.dev/
License: MIT
LicenseUrl: {REPO}/blob/v{version}/LICENSE
ShortDescription: Track work with TODOs and Git.
Description: Tonka links TODO comments to tasks and Git commits. Use tonka why to find the task behind a line of code after the comment has been removed.
Moniker: tonka
Tags:
- cli
- developer-tools
- git
- task-management
- todo
ReleaseNotesUrl: {REPO}/releases/tag/v{version}
""")
    print(folder)


if __name__ == "__main__":
    main()
