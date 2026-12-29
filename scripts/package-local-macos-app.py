#!/usr/bin/env python3
"""Package desktop-gpui into a standalone, ad-hoc signed macOS .app bundle (`Anarlog Local.app`).

Ensures macOS 14.2+ / 15+ TCC permissions (Microphone, System Audio Process Tap, Notifications)
and bundled notification/app icons work out of the box without any cloud dependencies.
"""

import argparse
import os
import plistlib
import shutil
import stat
import subprocess
import tempfile
from pathlib import Path


def build_app_bundle(binary: Path, out_app: Path, packaging_dir: Path) -> None:
    if not binary.is_file():
        raise SystemExit(f"Binary not found: {binary}")

    # Stage & codesign inside a clean temp directory first so macOS iCloud Desktop
    # FinderInfo / FileProvider xattrs never block `codesign`.
    with tempfile.TemporaryDirectory(prefix="anarlog-local-bundle-") as tmp_root:
        staged_app = Path(tmp_root) / out_app.name
        contents = staged_app / "Contents"
        macos_dir = contents / "MacOS"
        resources_dir = contents / "Resources"
        icons_dir = resources_dir / "icons"

        macos_dir.mkdir(parents=True, exist_ok=True)
        icons_dir.mkdir(parents=True, exist_ok=True)

        # 1. Copy main GPUI executable
        dest_bin = macos_dir / "desktop-gpui"
        shutil.copyfile(binary, dest_bin)
        dest_bin.chmod(0o755)

        # 2. Bundle icons & notification icons so Resources::current() / installed() resolves cleanly
        stable_icon = packaging_dir / "icons" / "stable" / "icon.icns"
        if stable_icon.is_file():
            shutil.copyfile(stable_icon, resources_dir / "AppIcon.icns")
            shutil.copyfile(stable_icon, icons_dir / "default.icns")

        src_resources = packaging_dir / "resources"
        if src_resources.is_dir():
            for sub in src_resources.iterdir():
                app_icns = sub / "AppIcon.icns"
                if sub.is_dir() and app_icns.is_file():
                    shutil.copyfile(app_icns, icons_dir / f"{sub.name}.icns")
                    sub_dest = resources_dir / sub.name
                    sub_dest.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(app_icns, sub_dest / "AppIcon.icns")

            notif_src = src_resources / "notification-icons"
            if notif_src.is_dir():
                shutil.copytree(notif_src, resources_dir / "notification-icons", dirs_exist_ok=True)

        # 3. Build complete Info.plist (merging upstream usage descriptions for Mic + System Audio Tap)
        base_plist_path = packaging_dir / "Info.plist"
        with base_plist_path.open("rb") as f:
            info = plistlib.load(f)

        info.update(
            {
                "CFBundleDevelopmentRegion": "en",
                "CFBundleDisplayName": "Anarlog Local",
                "CFBundleName": "Anarlog Local",
                "CFBundleExecutable": "desktop-gpui",
                "CFBundleIdentifier": "com.anarlog.gpui.local",
                "CFBundleInfoDictionaryVersion": "6.0",
                "CFBundlePackageType": "APPL",
                "CFBundleShortVersionString": "0.1.0-local",
                "CFBundleVersion": "1",
                "CFBundleIconFile": "AppIcon",
                "CFBundleIconName": "AppIcon",
                "LSMinimumSystemVersion": "14.2",
                "NSHighResolutionCapable": True,
                "NSSupportsAutomaticGraphicsSwitching": True,
            }
        )

        with (contents / "Info.plist").open("wb") as f:
            plistlib.dump(info, f)

        # 4. Strip any extended attributes and ad-hoc codesign with audio-input entitlements
        subprocess.run(["xattr", "-cr", str(staged_app)], check=True)
        entitlements = packaging_dir / "Entitlements.plist"
        cmd = ["codesign", "--force", "--deep"]
        if entitlements.is_file():
            cmd.extend(["--entitlements", str(entitlements)])
        cmd.extend(["--sign", "-", str(staged_app)])
        subprocess.run(cmd, check=True)

        if out_app.exists():
            shutil.rmtree(out_app)
        out_app.parent.mkdir(parents=True, exist_ok=True)
        shutil.move(str(staged_app), str(out_app))
        print(f"Packaged and signed: {out_app}")


def main() -> None:
    repo_root = Path(__file__).resolve().parents[1]
    default_bin = repo_root / "apps" / "desktop" / "target" / "debug" / "desktop-gpui"
    release_bin = repo_root / "apps" / "desktop" / "target" / "release" / "desktop-gpui"
    if release_bin.is_file():
        default_bin = release_bin

    parser = argparse.ArgumentParser(description="Bundle Anarlog Local.app for macOS")
    parser.add_argument("--binary", type=Path, default=default_bin, help="Path to desktop-gpui binary")
    parser.add_argument(
        "--output",
        type=Path,
        default=Path.home() / "Applications" / "Anarlog Local.app",
        help="Destination .app path (defaults to ~/Applications to avoid iCloud Desktop xattrs)",
    )
    args = parser.parse_args()

    packaging_dir = repo_root / "apps" / "desktop" / "packaging"
    build_app_bundle(args.binary.resolve(), args.output.resolve(), packaging_dir)


if __name__ == "__main__":
    main()
