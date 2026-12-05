#!/usr/bin/env python3
"""Observe a disposable add, or insert a collision just before root publication."""
import json
import os
from pathlib import Path
import stat
import subprocess
import sys


def info(path):
    try:
        meta = path.lstat()
    except FileNotFoundError:
        return None
    kind = stat.S_IFMT(meta.st_mode)
    return {
        "inode": meta.st_ino,
        "uid": meta.st_uid,
        "mode": f"{stat.S_IMODE(meta.st_mode):04o}",
        "kind": stat.filemode(kind)[0],
    }


def collision_value(path, kind):
    if kind == "directory":
        return sorted(x.name for x in path.iterdir())
    if kind == "file":
        return path.read_text()
    if kind == "link":
        return os.readlink(path)
    raise AssertionError(kind)


def before_publish(stage, final):
    kind = os.environ["JW_PRIVATE_SUBTREE_COLLISION"]
    result = {
        "stage": info(stage),
        "parent": info(final.parent),
        "initial_final": info(final),
        "same_parent": stage.parent == final.parent,
    }
    assert result["initial_final"] is None and result["same_parent"], result
    if kind == "directory":
        final.mkdir()
    elif kind == "file":
        with final.open("x") as file:
            file.write("independent collider")
    elif kind == "link":
        final.symlink_to("../does-not-exist")
    else:
        assert kind == "observe"
    if kind != "observe":
        result.update(collision=info(final), value=collision_value(final, kind))
    return result


def after_provider(target, root):
    def names(domain):
        return subprocess.check_output(
            ["jj", "--ignore-working-copy", domain, "list", "-T", 'name ++ "\\n"'],
            cwd=target,
            text=True,
        ).splitlines()

    payload = target / root
    managed = Path(os.environ["JW_PRIVATE_SUBTREE_MANAGED"])
    registration = {
        "workspaces": names("workspace"),
        "bookmarks": names("bookmark"),
        "managed": [
            json.loads(path.read_text())["metadata"]["workspace_name"]
            for path in managed.glob("*.json")
        ],
    }
    result = {
        "workspace": info(target),
        "parent": info(payload.parent),
        "payload": info(payload),
        "jj": info(target / ".jj"),
        "registration": registration,
        "tracked_exists": (target / "tracked").is_file(),
        "link_exists": os.path.lexists(target / "link-ok"),
        "stages": sorted(
            str(p.relative_to(target)) for p in target.rglob(".diff-dirs-sync-*")
        ),
        "first": info(payload / ".bun/package-00000") if payload.is_dir() else None,
        "first_leaf": (payload / ".bun/package-00000/file-0").is_file()
        if payload.is_dir()
        else False,
        "second_leaf": (payload / ".bun/package-00001/file-0").is_file()
        if payload.is_dir()
        else False,
    }
    kind = os.environ.get("JW_PRIVATE_SUBTREE_COLLISION")
    if kind in ("directory", "file", "link"):
        result["collision_value"] = collision_value(payload, kind)
    return result


if __name__ == "__main__":
    # Both calls have two arguments: a stage pathname is absolute; the selected
    # occurrence supplied by the observation call is workspace-relative.
    first, second = map(Path, sys.argv[1:])
    if second.is_absolute():
        result = before_publish(first, second)
        name = "before"
    else:
        result = after_provider(first, second)
        name = "after"
    out = Path(os.environ["JW_PRIVATE_SUBTREE_RECEIPT"]) / f"{name}.json"
    with out.open("x") as file:
        file.write(json.dumps(result) + "\n")
