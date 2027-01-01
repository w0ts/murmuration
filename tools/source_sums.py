#!/usr/bin/env python3
"""A sum over each source folder that base/public.json names: source_sums.py [tree]      JSON: {folder: sum}. Reads only.

Over the names and contents of the files, without what building makes. texts.py puts it into a package, so that it says of which
source it is.

SPDX-License-Identifier: AGPL-3.0-or-later"""
import hashlib
import json
import os
import pathlib
import sys

MADE = {"node_modules", "target", "out", ".git", "__pycache__", ".svelte-kit", ".cache", ".ruff_cache", ".idea", ".vscode"}
NOT_SOURCE = (".pyc", ".log", ".zip", ".orig", ".rej", ".DS_Store")


def files(at):
    if at.is_file():
        yield at
        return
    if not at.is_dir():
        raise FileNotFoundError(f"{at}: not there")
    for folder, below, names in os.walk(at):
        below[:] = [b for b in below if b not in MADE]
        yield from (pathlib.Path(folder) / n for n in [*names, *(b for b in below if (pathlib.Path(folder) / b).is_symlink())] if not n.endswith(NOT_SOURCE))


def summed(tree, name):
    whole = hashlib.sha256()
    for file in sorted(files(tree / name)):
        data = os.readlink(file).encode() if file.is_symlink() else file.read_bytes()
        whole.update(f"{file.relative_to(tree).as_posix()}\0{hashlib.sha256(data).hexdigest()}\n".encode())
    return whole.hexdigest()


def sums(tree):
    """Of the folders that are there: a public copy may be without one."""
    plan = json.loads((tree / "base/public.json").read_text(encoding="utf-8"))
    names = sorted({*plan["with"], *(f for folders in plan["folders"].values() for f in folders)})
    return {name: summed(tree, name) for name in names if (tree / name).exists()}


if __name__ == "__main__":
    print(json.dumps(sums(pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).parent.parent).resolve()), indent=1))
