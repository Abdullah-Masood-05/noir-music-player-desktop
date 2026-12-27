"""Add whichever ARM packages exist to a release's checksums and notes.

Usage:
  python add_arm_assets.py --version X --arm-dir DIR --sums SHA256SUMS \
      --notes BODY.md --out-dir DIR

Writes SHA256SUMS and notes.md to --out-dir. A missing ARM file is reported as
a GitHub `::warning::` and left out of both; a file without a matching .sha256
sidecar is an error.
"""

import argparse
import hashlib
import pathlib
import re

SUFFIXES = ('windows-arm64-installer.exe', 'windows-arm64-portable.zip', 'linux-arm64.AppImage')
HEADING = '### ARM Computers (Early Builds)'


def arm_section(version, present):
    installer, portable, appimage = (f'noir-player-{version}-{suffix}' for suffix in SUFFIXES)
    lines = [
        HEADING,
        '',
        "These are early builds for ARM computers. They open and pass the automated tests "
        "on ARM machines, but haven't been tried on everyday ARM devices yet.",
        '',
    ]
    windows = None
    if installer in present and portable in present:
        windows = f'`{installer}`, or the `.zip` to run it without installing.'
    elif installer in present:
        windows = f'`{installer}`.'
    elif portable in present:
        windows = f'`{portable}`, which runs without installing.'
    if windows:
        lines.append(f'- **Windows on ARM**: {windows}')
    if appimage in present:
        lines.append(
            f'- **Linux on ARM**: `{appimage}`, for Ubuntu 22.04, Debian 12 or newer. '
            'Mark it as executable, then open it.')
    lines += [
        "- **Known limits**: Saving as MP3 isn't available on ARM yet, and on Windows some "
        "Discover songs may not download. These builds can't update themselves, so get new "
        'versions from this page.',
        '- **Not sure which one you need?** Most Windows PCs use the `x64` files.',
    ]
    return '\n'.join(lines) + '\n'


def main():
    parser = argparse.ArgumentParser()
    for name in ('version', 'arm-dir', 'sums', 'notes', 'out-dir'):
        parser.add_argument(f'--{name}', required=True)
    args = parser.parse_args()
    arm_dir, out_dir = pathlib.Path(args.arm_dir), pathlib.Path(args.out_dir)

    sums = {}
    for line in pathlib.Path(args.sums).read_text(encoding='utf-8').splitlines():
        digest, name = line.split('  ', 1)
        sums[name] = digest

    present = []
    for suffix in SUFFIXES:
        name = f'noir-player-{args.version}-{suffix}'
        asset = arm_dir / name
        if not asset.is_file():
            print(f'::warning::ARM package missing from this release: {name}')
            sums.pop(name, None)
            continue
        assert asset.stat().st_size > 0, f'Empty file: {name}'
        with asset.open('rb') as source:
            digest = hashlib.file_digest(source, 'sha256').hexdigest()
        sidecar = (arm_dir / f'{name}.sha256').read_text(encoding='utf-8')
        assert sidecar == f'{digest}  {name}\n', f'Checksum mismatch: {name}'
        sums[name] = digest
        present.append(name)

    notes = pathlib.Path(args.notes).read_text(encoding='utf-8').replace('\r\n', '\n')
    # Replace an earlier ARM section, so running this twice does not repeat it.
    notes = re.sub(r'^' + re.escape(HEADING) + r'\n.*?(?=^##|\Z)', '', notes, flags=re.M | re.S)
    notes = notes.rstrip() + '\n'
    if present:
        notes += '\n\n' + arm_section(args.version, present)

    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / 'SHA256SUMS').write_text(
        ''.join(f'{sums[name]}  {name}\n' for name in sorted(sums)), encoding='utf-8', newline='\n')
    (out_dir / 'notes.md').write_text(notes, encoding='utf-8', newline='\n')


if __name__ == '__main__':
    main()
