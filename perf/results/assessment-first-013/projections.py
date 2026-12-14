#!/usr/bin/env python3
"""Exercises the 0.13 candidate independently of timed trials."""
import json
import subprocess
import tempfile
from pathlib import Path
from commands import here, isolated, jj, run


def check(writable):
    with tempfile.TemporaryDirectory(dir=here) as tmp:
        base = Path(tmp)
        env = isolated(base)
        src = base / "repo"
        jw = here / "new/target/release/jw"
        run([jj, "git", "init", "--no-colocate", src], base, env, 0o022)
        (src / ".gitignore").write_text("packages/\n")
        run([jj, "commit", "-m", "fixture"], src, env, 0o022)
        run([jw, "add", "a", "b", "--cow", "--no-colocate", "--no-links", "--no-bookmark", "--no-copy-ignored"], src, env, 0o022)
        leaf = Path("packages/app/cache/f")
        (src / leaf.parent).mkdir(parents=True)
        (src / leaf).write_text("donor")
        (src / "packages/nohit").mkdir()
        a = base / "repo.a"
        b = base / "repo.b"
        if not writable:
            (a / "packages").mkdir(mode=0o550)
        args = [jw, "reseed", "a", "b", "--from", src, "--allow-unbookmarked", "--copy-ignored",
                "packages/*/cache", "--format=json"]
        preview = json.loads(run(args + ["--dry-run", "--inspect"], src, env, 0o022))["preview"]["inspection"]
        assert not any((t / leaf).exists() for t in [a, b])
        trace = base / "exec.trace"
        r = subprocess.run(["strace", "-qq", "-f", "-s", "300", "-e", "trace=openat", "-o", trace, *args],
                           cwd=src, env=env, capture_output=True, text=True, umask=0o022)
        result = json.loads(r.stdout)
        opens = [l.split(str(src), 1)[-1].split('"', 1)[0] or "." for l in trace.read_text().splitlines()
                 if ("\"" + str(src) + "/packages" in l or "\"" + str(src) + "\"" in l) and "O_DIRECTORY" in l]
        for t in [a, b]:
            assert not (t / "packages/nohit").exists()
        print(json.dumps(dict(writable=writable, exit=r.returncode, reported_source=result["source_diagnostics"]["ordinary"],
            error=(result.get("error") or {}).get("phase"), cause=(result.get("error") or {}).get("message"),
            donor_directory_open_arguments=opens,
            lanes=[dict(name=v["name"], preview_dirs=v["would_create_dirs"], obstruction=v["obstruction"],
                preview_donor_reads=preview.get("donor_listings"), status=o["status"],
                actual_dirs=o["ordinary"]["report"]["completed"]["directories_created"],
                planned=o["ordinary"]["report"]["planned"], observed_different=o["ordinary"]["report"]["observed"]["different"],
                present=(t / leaf).is_file()) for v, o, t in zip(preview["lanes"], result["receivers"], [a, b])])).replace(str(base), "$CASE"))
        if not writable:
            (a / "packages").chmod(0o750)
        else:
            marker = leaf.parent / ".git"
            (b / marker).mkdir()
            r = subprocess.run(args, cwd=src, env=env, capture_output=True, text=True, umask=0o022)
            err = json.loads(r.stdout)["error"]
            print(json.dumps(dict(receiver_only_admin=True, exit=r.returncode,
                lane=err["receiver"], reported=err["path"]["display"] if err["path"] else None,
                message=err["message"], real=str(b / marker), donor_has_marker=(src / marker).exists(),
                target_has_marker=(b / marker).is_dir())).replace(str(base), "$CASE"))


if __name__ == "__main__":
    check(True)
    check(False)
