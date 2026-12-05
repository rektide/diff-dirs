#!/usr/bin/env python3
"""Run matched real JW adds and publication controls in disposable repositories."""
import argparse
from collections import Counter
from contextlib import contextmanager
import csv
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import re
import resource
import stat
import sys
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
SCRATCH = HERE.parents[2] / ".test-agent/private-subtree-jw"
LOCK = SCRATCH.parent / "sol-transfer-measure.lock"
MODES = ("stock", "off", "staged", "direct")
PRIVATE = ("staged", "direct")
STAMP = 1_700_000_000_123_456_789
LEAVES = 8
UID = os.geteuid()


def require(condition, detail):
    if not condition:
        raise AssertionError(detail)


def run(args, **kwargs):
    result = subprocess.run(args, **kwargs, capture_output=True, text=True)
    require(result.returncode == 0, (args, result.stdout, result.stderr))
    return result.stdout.strip()


@contextmanager
def scratch_case(output):
    with tempfile.TemporaryDirectory(prefix="case-", dir=output) as path:
        case = Path(path)
        try:
            yield case
        finally:
            # Restore only owned scratch directory permissions, never follow links.
            for root, dirs, _ in os.walk(case, followlinks=False):
                Path(root).chmod(0o700)
                for name in dirs:
                    child = Path(root) / name
                    if not child.is_symlink():
                        child.chmod(0o700)


def regular(path, text, mode=0o644, stamp=STAMP):
    path.write_bytes(text)
    path.chmod(mode)
    os.utime(path, ns=(stamp, stamp))


def synthetic(root, packages, control=False):
    root.mkdir()
    root.chmod(0o755)
    packages_root = root / ".bun"
    packages_root.mkdir()
    packages_root.chmod(0o755)
    for n in range(packages):
        package = packages_root / f"package-{n:05d}"
        package.mkdir()
        package.chmod(0o755)
        for leaf in range(LEAVES):
            # The extent witness should be larger than inline Btrfs storage.
            if control and (n, leaf) == (0, 0):
                data = random.Random(14).randbytes(256 * 1024)
            else:
                data = f"{n}:{leaf}\n".encode() * 8
            regular(
                package / f"file-{leaf}",
                data,
                0o751 if leaf % 2 else 0o644,
                STAMP + n * LEAVES + leaf,
            )
        if control and n == 0:
            package.chmod(0o550)
    (root / "dangling").symlink_to("./absent/../missing")
    (root / "absolute").symlink_to(root / ".bun/package-00000/file-0")
    if control:
        root.chmod(0o550)


def inventory(root):
    entries = {}
    stack = [root]
    while stack:
        path = stack.pop()
        m = path.lstat()
        relative = str(path.relative_to(root))
        mode = stat.S_IMODE(m.st_mode)
        if stat.S_ISLNK(m.st_mode):
            entries[relative] = ("link", os.readlink(path))
        elif stat.S_ISDIR(m.st_mode):
            entries[relative] = ("dir", mode)
            stack.extend(sorted(path.iterdir(), reverse=True))
        else:
            require(stat.S_ISREG(m.st_mode), f"unexpected kind: {path}")
            entries[relative] = (
                "file",
                mode,
                m.st_mtime_ns,
                m.st_size,
                hashlib.sha256(path.read_bytes()).hexdigest(),
            )
    return entries


def extent_map(path):
    with path.open("rb") as file:
        os.fsync(file.fileno())
    text = run(["xfs_io", "-r", "-c", "fiemap -v", path])
    extents = re.findall(
        r"\[(\d+)\.\.(\d+)\]:\s+(\d+)\.\.(\d+)\s+\d+\s+(0x[0-9a-f]+)", text
    )
    require(extents and all(int(row[-1], 16) & 0x2000 for row in extents), text)
    return [list(map(int, row[:4])) for row in extents]


def verify_cow(source, target):
    require(source.stat().st_ino != target.stat().st_ino, "clones share an inode")
    shared = extent_map(source)
    require(shared == extent_map(target), "extent maps differ")
    for changed, peer in ((target, source), (source, target)):
        peer_before = peer.read_bytes()
        unchanged = changed.read_bytes()[8192:]
        with changed.open("r+b") as output:
            output.write(os.urandom(8192))
            output.flush()
            os.fsync(output.fileno())
        require(
            peer.read_bytes() == peer_before
            and changed.read_bytes()[8192:] == unchanged,
            "CoW write changed peer or tail",
        )
    return shared


class Case:
    def __init__(
        self,
        args,
        case,
        *,
        relative="node_modules",
        packages=2,
        dependency=None,
        control=True,
        route=None,
        missing_link=False,
        default_path=False,
    ):
        self.args = args
        self.path = case
        self.donor = case / "donor"
        self.target = case / ("donor.receiver" if default_path else "receiver")
        self.default_path = default_path
        self.relative = Path(relative)
        self.source_payload = self.donor / relative
        self.payload = self.target / relative
        self.link_target = case / "link-target"
        self.link_target.write_text("outside both workspaces\n")
        self.env = {
            key: value
            for key, value in os.environ.items()
            if not key.startswith(
                ("JJ_", "JW_", "JUI_", "GIT_", "XDG_", "DIFF_DIRS_", "LD_")
            )
        }
        for key, name in (
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_DATA_HOME", "data"),
            ("TMPDIR", "tmp"),
        ):
            dest = case / name
            dest.mkdir()
            self.env[key] = str(dest)
        self.env.update(
            JJ_CONFIG="",
            JJ_USER="Private payload experiment",
            JJ_EMAIL="experiment@example.invalid",
            LC_ALL="C",
            PATH=f"{args.bin_directory}:{self.env['PATH']}",
        )
        self.jj("git", "init", "--no-colocate", self.donor, cwd=case)
        (self.donor / ".gitignore").write_text(f"/{relative}/\n/unselected/\n")
        (self.donor / "tracked").write_text("tracked checkout content\n")
        config = (
            '[[link]]\nsource="link-ok"\n'
            f"target={json.dumps(str(self.link_target))}\nrequired=true\n"
        )
        if missing_link:
            config += (
                '[[link]]\nsource="z-missing"\n'
                'target="../no-such-link-target"\nrequired=true\n'
            )
        (self.donor / ".jwlinks.toml").write_text(config)
        if route:
            parent = self.source_payload.parent
            parent.mkdir()
            parent.chmod(route[1])
            if route[0] == "tracked":
                (parent / "keep").write_text("tracked routing sibling\n")
        self.jj("commit", "-m", "Track fixture")
        config_path = Path(self.jj("config", "path", "--repo"))
        self.managed = config_path.parent / "jj-waltz/workspaces"
        # An excluded FIFO exercises preservation before candidate effects.
        (self.donor / "unselected").mkdir()
        os.mkfifo(self.donor / "unselected/excluded")
        if dependency:
            run(["cp", "-a", "--reflink=always", "--", dependency, self.source_payload])
        else:
            synthetic(self.source_payload, packages, control=control)

    def jj(self, *args, cwd=None):
        return run([self.args.jj, *args], cwd=cwd or self.donor, env=self.env)

    def invoke(
        self,
        mode,
        mask,
        *,
        observe=False,
        collision=None,
        trace=None,
        inject=None,
        mount=None,
    ):
        binary = self.args.build / ("jw-stock" if mode == "stock" else "jw-experiment")
        cmd = [
            binary,
            "add",
            "receiver",
            "--cow",
            "--no-colocate",
            "--bookmark",
            "receiver",
            "--copy-ignored",
            str(self.relative),
        ]
        if not self.default_path:
            cmd.extend(["--path", self.target])
        env = dict(self.env)
        if mode != "stock":
            env["JW_PRIVATE_SUBTREE_EXPERIMENT"] = mode
        if observe or collision:
            receipt = self.path / "receipt"
            receipt.mkdir()
            env["JW_PRIVATE_SUBTREE_RECEIPT"] = str(receipt)
            env["JW_PRIVATE_SUBTREE_MANAGED"] = str(self.managed)
            env["JW_PRIVATE_SUBTREE_OBSERVE"] = str(HERE / "hooks.py")
        if collision:
            env["JW_PRIVATE_SUBTREE_COLLISION"] = collision
            env["JW_PRIVATE_SUBTREE_BEFORE_PUBLISH"] = str(HERE / "hooks.py")
        if trace:
            options = (
                []
                if inject is None
                else ["-e", f"inject=ioctl:error=EIO:when={inject}"]
            )
            cmd = [
                "strace",
                "-f",
                "-qq",
                "-yy",
                "-s",
                "4096",
                "-e",
                "trace=ioctl,mkdir,mkdirat,rename,renameat,renameat2",
                "-o",
                trace,
                *options,
                *cmd,
            ]
        if mount:
            cmd = [
                "unshare",
                "-Urm",
                "--propagation",
                "private",
                "sh",
                "-ec",
                'mount -t tmpfs none "$1"; shift; exec "$@"',
                "mount-control",
                mount,
                *cmd,
            ]
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        start = time.perf_counter_ns()
        result = subprocess.run(
            cmd, cwd=self.donor, env=env, umask=mask, capture_output=True, text=True
        )
        elapsed = time.perf_counter_ns() - start
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        match = re.findall(r"^private-payload (.+)$", result.stderr, re.M)
        require(len(match) <= 1, result.stderr)
        parsed = (
            dict(piece.split("=", 1) for piece in match[0].split()) if match else {}
        )
        for field in ("core_ns", "reflinked", "copied", "dirs", "links"):
            if field in parsed:
                parsed[field] = int(parsed[field])
        require(not parsed or parsed["mode"] == mode, parsed)
        parsed.pop("mode", None)
        return result, {
            "wall_ns": elapsed,
            "user_us": round((after.ru_utime - before.ru_utime) * 1e6),
            "system_us": round((after.ru_stime - before.ru_stime) * 1e6),
            **parsed,
        }

    def receipt(self, phase):
        path = self.path / "receipt" / f"{phase}.json"
        return json.loads(path.read_text()) if path.is_file() else None

    def verify_outer(self, succeeded):
        require(os.path.lexists(self.target) == succeeded, self.target)
        names = {
            "workspaces": self.jj(
                "workspace", "list", "-T", 'name ++ "\\n"'
            ).splitlines(),
            "bookmarks": self.jj(
                "bookmark", "list", "-T", 'name ++ "\\n"'
            ).splitlines(),
            "managed": [
                json.loads(path.read_text())["metadata"]["workspace_name"]
                for path in self.managed.glob("*.json")
            ],
        }
        require(all(("receiver" in row) == succeeded for row in names.values()), names)
        require(
            self.link_target.read_text() == "outside both workspaces\n",
            self.link_target,
        )
        require(
            stat.S_ISFIFO((self.donor / "unselected/excluded").lstat().st_mode),
            self.donor,
        )
        if succeeded:
            require((self.target / ".jj").is_dir(), self.target)
            require(
                (self.target / "tracked").read_text() == "tracked checkout content\n",
                self.target,
            )
            require(
                os.readlink(self.target / "link-ok") == str(self.link_target),
                self.target,
            )
            require(not os.path.lexists(self.target / "unselected"), self.target)
        return names

    def verify_payload(self, expected):
        obtained = inventory(self.payload)
        require(obtained == expected, f"payload inventory mismatch: {self.payload}")
        require(
            not list(self.target.rglob(".diff-dirs-sync-*")),
            f"stage survived: {self.target}",
        )


def trace_counts(case, trace):
    lines = [line.split(maxsplit=1)[1] for line in trace.read_text().splitlines()]
    successful = [line for line in lines if line.endswith("= 0")]
    root_moves = [
        line
        for line in successful
        if line.startswith("renameat2(")
        and "RENAME_NOREPLACE" in line
        and f'"{case.payload}"' in line
    ]
    stages = [line.split('"')[1] for line in root_moves]
    roots = [str(case.payload), *stages]
    out = Counter(root_renames=len(root_moves))
    for line in successful:
        if line.startswith("ioctl(") and "FICLONE" in line:
            if any(f"<{root}/.bun/" in line for root in roots):
                out["clones"] += 1
        elif line.startswith(("mkdir(", "mkdirat(")):
            path = line.split('"')[1]
            if Path(path).name.startswith(".diff-dirs-sync-") and (
                path in stages or any(path.startswith(f"{root}/") for root in roots)
            ):
                out["arenas"] += 1
        elif line.startswith(("rename(", "renameat(")):
            if (
                any(f'"{root}/' in line for root in roots)
                and "/.diff-dirs-sync-" in line
            ):
                out["leaf_renames"] += 1
    return {
        name: out[name] for name in ("clones", "root_renames", "arenas", "leaf_renames")
    }


def find_second_package_ioctl(case, trace):
    seen = Counter()
    second = "/.bun/package-00001/"
    for line in trace.read_text().splitlines():
        pid, body = line.split(maxsplit=1)
        if body.startswith("ioctl("):
            seen[pid] += 1
            if "FICLONE" in body and str(case.target) in body and second in body:
                return seen[pid]
    raise AssertionError(f"no clone for second package in {trace}")


def measurements(args, output):
    fixtures = [("synthetic", None)]
    if args.payload:
        snapshot = output / "dependency-snapshot"
        run(["cp", "-a", "--reflink=always", "--", args.payload, snapshot])
        fixtures.append(("dependency", snapshot))
    facts = {}
    fields = (
        "fixture",
        "repeat",
        "order",
        "mode",
        "wall_ns",
        "core_ns",
        "user_us",
        "system_us",
        "status",
        "reflinked",
        "copied",
        "dirs",
        "links",
    )
    with (output / "timing.csv").open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fields)
        writer.writeheader()
        for repeat in range(args.repeats):
            shift = repeat % len(MODES)
            modes = MODES[shift:] + MODES[:shift]
            for label, dependency in (
                fixtures if repeat % 2 == 0 else reversed(fixtures)
            ):
                for order, mode in enumerate(modes):
                    with scratch_case(output) as path:
                        case = Case(
                            args,
                            path,
                            packages=args.packages,
                            dependency=dependency,
                            control=False,
                        )
                        expected = inventory(case.source_payload)
                        result, row = case.invoke(mode, 0o077)
                        require(result.returncode == 0, (result.stdout, result.stderr))
                        case.verify_outer(True)
                        case.verify_payload(expected)
                        counts = Counter(row[0] for row in expected.values())
                        if mode != "stock":
                            require(
                                row["status"] == "ok"
                                and row["reflinked"] == counts["file"]
                                and row["copied"] == 0,
                                row,
                            )
                            require(
                                row["dirs"] == counts["dir"]
                                and row["links"] == counts["link"],
                                row,
                            )
                        if label not in facts:
                            normalized = dict(expected)
                            if label == "synthetic":
                                normalized["absolute"] = (
                                    "link",
                                    "<donor>/node_modules/.bun/package-00000/file-0",
                                )
                            facts[label] = {
                                "counts": dict(counts),
                                "logical_file_bytes": sum(
                                    v[3] for v in expected.values() if v[0] == "file"
                                ),
                                "inventory_sha256": hashlib.sha256(
                                    json.dumps(normalized, sort_keys=True).encode()
                                ).hexdigest(),
                                "origin": str(args.payload) if dependency else None,
                            }
                        writer.writerow(
                            dict(
                                fixture=label,
                                repeat=repeat,
                                order=order,
                                mode=mode,
                                **row,
                            )
                        )
                        stream.flush()
                        print(
                            label,
                            repeat,
                            mode,
                            f"{row['wall_ns'] / 1e6:.1f} ms",
                            flush=True,
                        )
    (output / "fixtures.json").write_text(json.dumps(facts, indent=2) + "\n")


def mode_info(path):
    attrs = path.stat()
    return {"uid": attrs.st_uid, "mode": f"{stat.S_IMODE(attrs.st_mode):04o}"}


def authority(args, output):
    rows = []
    # Stock sees the same selected source and the same native creation path.
    # The receiver's mode is observed rather than modified. Test the inherited
    # mask, a public and a group-writable case, and two nested route shapes.
    layouts = [
        ("ambient-default", args.ambient, "node_modules", None),
        ("public-default", 0o022, "node_modules", None),
        ("group-default", 0o002, "node_modules", None),
        ("private-default", 0o077, "node_modules", None),
        ("public-tracked-route", 0o022, "routing/cache", ("tracked", 0o755)),
        ("private-tracked-route", 0o077, "routing/cache", ("tracked", 0o755)),
        ("custom-private-donor-route", 0o022, "routing/cache", ("tracked", 0o700)),
        ("public-created-route", 0o022, "routing/cache", ("new", 0o755)),
        ("private-created-route", 0o077, "routing/cache", ("new", 0o755)),
    ]
    for layout, mask, relative, route in layouts:
        for mode in MODES:
            with scratch_case(output) as path:
                case = Case(
                    args,
                    path,
                    relative=relative,
                    route=route,
                    default_path=route is None,
                )
                result, core = case.invoke(
                    mode,
                    mask,
                    observe=mode != "stock",
                    collision="observe" if mode in PRIVATE else None,
                )
                succeeded = result.returncode == 0
                case.verify_outer(succeeded)
                after = case.receipt("after")
                before = case.receipt("before")
                if succeeded:
                    case.verify_payload(inventory(case.source_payload))
                    workspace = mode_info(case.target)
                    final_parent = mode_info(case.payload.parent)
                    if mode in PRIVATE:
                        require(
                            before["parent"]["mode"] == "0700"
                            and before["parent"]["uid"] == UID,
                            before,
                        )
                else:
                    require(
                        mode in PRIVATE
                        and "same-UID mode-0700 parent" in result.stderr,
                        result.stderr,
                    )
                    require(after["payload"] is None and after["stages"] == [], after)
                    workspace = {
                        name: after["workspace"][name] for name in ("uid", "mode")
                    }
                    final_parent = None
                expected_workspace = f"{0o777 & ~mask:04o}"
                require(
                    workspace == {"mode": expected_workspace, "uid": UID}, workspace
                )
                provider_error = next(
                    (
                        line.strip()
                        for line in result.stderr.splitlines()
                        if "observed uid=" in line
                    ),
                    None,
                )
                rows.append(
                    {
                        "layout": layout,
                        "mode": mode,
                        "umask": f"{mask:04o}",
                        "success": succeeded,
                        "workspace": workspace,
                        "routing_donor": mode_info(case.source_payload.parent),
                        "parent_prepublication": None
                        if before is None
                        else before["parent"],
                        "parent_at_provider_return": None
                        if after is None
                        else after["parent"],
                        "parent_final": final_parent,
                        "error": provider_error,
                        "directories_completed": core.get("dirs"),
                    }
                )
                print(layout, mode, succeeded, flush=True)
    (output / "authority.json").write_text(json.dumps(rows, indent=2) + "\n")


def check_after_provider(receipt):
    require(receipt["jj"]["kind"] == "d" and receipt["tracked_exists"], receipt)
    require(not receipt["link_exists"] and not receipt["stages"], receipt)
    require(
        all("receiver" in names for names in receipt["registration"].values()),
        receipt,
    )


def controls(args, output):
    rows = []
    for mode in MODES:
        # A separate kernel trace gives an exact per-thread injection index for
        # the next fresh add. Neither trace contributes to the timing matrix.
        trace = output / f"{mode}-success.strace"
        with scratch_case(output) as path:
            case = Case(args, path)
            expected = inventory(case.source_payload)
            result, core = case.invoke(
                mode, 0o077, observe=mode != "stock", trace=trace
            )
            require(result.returncode == 0, result.stderr)
            case.verify_outer(True)
            case.verify_payload(expected)
            after = case.receipt("after")
            if after:
                check_after_provider(after)
            expected_traced = {
                "arenas": {"stock": 3, "off": 3, "staged": 4, "direct": 1}[mode],
                "root_renames": int(mode in PRIVATE),
                "leaf_renames": 0 if mode == "direct" else 18,
                "clones": 16,
            }
            traced = trace_counts(case, trace)
            require(traced == expected_traced, traced)
            injection_index = find_second_package_ioctl(case, trace)
            leaf = ".bun/package-00000/file-0"
            sharing = verify_cow(case.source_payload / leaf, case.payload / leaf)
            rows.append(
                dict(
                    mode=mode,
                    scenario="success",
                    **core,
                    trace=traced,
                    shared_extents=sharing,
                    after_provider=after,
                )
            )

        scenarios = ["clone-eio", "required-link", "administrative-entry"]
        if mode in PRIVATE:
            scenarios += ["collision-file", "collision-directory", "collision-link"]
        if args.mount_control:
            scenarios.append("mounted-source")
        for scenario in scenarios:
            with scratch_case(output) as path:
                case = Case(args, path, missing_link=scenario == "required-link")
                expected = inventory(case.source_payload)
                options = dict(observe=mode != "stock")
                collision = None
                if scenario == "clone-eio":
                    options.update(
                        trace=output / f"{mode}-fault.strace", inject=injection_index
                    )
                elif scenario.startswith("collision-"):
                    collision = scenario.removeprefix("collision-")
                    options["collision"] = collision
                elif scenario == "administrative-entry":
                    (case.source_payload / ".bun/package-00001/.git").write_text(
                        "administrative entry\n"
                    )
                elif scenario == "mounted-source":
                    mount = case.source_payload / ".bun/package-00001/mounted"
                    mount.mkdir()
                    options["mount"] = mount
                result, core = case.invoke(mode, 0o077, **options)
                require(
                    result.returncode != 0
                    and "cleanup also failed" not in result.stderr,
                    result.stderr,
                )
                case.verify_outer(False)
                before = case.receipt("before")
                after = case.receipt("after")
                message = {
                    "clone-eio": "Input/output error",
                    "required-link": "required link target is missing",
                    "administrative-entry": "administrative entry",
                    "mounted-source": "mounted filesystem boundary",
                }.get(scenario, "File exists")
                require(message in result.stderr, (scenario, result.stderr))
                fault = None
                if scenario == "clone-eio":
                    (fault,) = (
                        line
                        for line in options["trace"].read_text().splitlines()
                        if "(INJECTED)" in line
                    )
                    require(
                        "FICLONE" in fault and "/.bun/package-00001/" in fault, fault
                    )
                    if mode == "direct":
                        require(
                            re.search(
                                r"/\.diff-dirs-sync-[^/]+/\.bun/package-00001/file-0>",
                                fault,
                            ),
                            fault,
                        )
                if scenario == "clone-eio":
                    require("file-0" in result.stderr, result.stderr)
                if after:
                    check_after_provider(after)
                    require(core["copied"] == 0, core)
                if scenario == "mounted-source":
                    require(after is None and not core.get("status"), core)
                    mount.rmdir()
                if scenario == "administrative-entry":
                    (case.source_payload / ".bun/package-00001/.git").unlink()
                if after and collision:
                    require(
                        before["stage"]["mode"] == "0550" and before["same_parent"],
                        before,
                    )
                    require(
                        before["collision"] == after["payload"]
                        and before["value"] == after["collision_value"],
                        (before, after),
                    )
                    require(
                        core["status"] == "error"
                        and core["reflinked"] == 0
                        and core["dirs"] == 0,
                        core,
                    )
                elif after and scenario == "required-link":
                    require(core["status"] == "ok" and core["reflinked"] == 16, core)
                    require(
                        after["payload"]["mode"] == after["first"]["mode"] == "0550",
                        after,
                    )
                    require(after["first_leaf"] and after["second_leaf"], after)
                elif after and scenario in {"clone-eio", "administrative-entry"}:
                    if mode in PRIVATE:
                        require(
                            after["payload"] is None
                            and core["reflinked"] == core["dirs"] == core["links"] == 0,
                            (after, core),
                        )
                    else:
                        require(
                            after["first"]["mode"] == "0550"
                            and after["first_leaf"]
                            and not after["second_leaf"],
                            after,
                        )
                        require(core["reflinked"] == 8, core)
                require(
                    inventory(case.source_payload) == expected, "rollback changed donor"
                )
                error = result.stderr.replace(str(case.path), "<case>").splitlines()
                rows.append(
                    dict(
                        mode=mode,
                        scenario=scenario,
                        **core,
                        before_publish=before,
                        after_provider=after,
                        injected=None
                        if fault is None
                        else fault.split(maxsplit=1)[1].replace(
                            str(case.path), "<case>"
                        ),
                        error=[
                            line
                            for line in error
                            if not line.startswith("private-payload")
                        ],
                        outer_checkout_absent=True,
                        outer_registration_bookmark_record_absent=True,
                    )
                )
                print(mode, scenario, flush=True)
    (output / "controls.json").write_text(json.dumps(rows, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path)
    parser.add_argument(
        "output", type=Path, help="new output directory within experiment scratch"
    )
    parser.add_argument(
        "--jj",
        type=Path,
        required=True,
        help="real JJ executable; no configuration-dependent shim",
    )
    parser.add_argument(
        "--only", choices=("authority", "controls", "timing", "all"), default="all"
    )
    parser.add_argument("--packages", type=int, default=1500)
    parser.add_argument("--repeats", type=int, default=8)
    parser.add_argument(
        "--payload",
        type=Path,
        help="existing dependency directory to snapshot with required CoW",
    )
    parser.add_argument(
        "--mount-control",
        action="store_true",
        help="use an isolated user/mount namespace with a tmpfs child",
    )
    args = parser.parse_args()
    require(
        args.packages > 0 and args.repeats > 0, "use positive --packages and --repeats"
    )
    require(UID != 0, "run rollback and permission controls as an unprivileged user")
    args.build = args.build.resolve(strict=True)
    args.jj = args.jj.resolve(strict=True)
    if args.payload:
        args.payload = args.payload.resolve(strict=True)
    output = args.output.resolve()
    require(
        output.is_relative_to(SCRATCH) and output != SCRATCH,
        f"place output below {SCRATCH}",
    )
    args.ambient = os.umask(0)
    os.umask(args.ambient)
    with LOCK.open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        output.mkdir()
        args.bin_directory = output / "bin"
        args.bin_directory.mkdir()
        (args.bin_directory / "jj").symlink_to(args.jj)
        (args.bin_directory / "python3").symlink_to(Path(sys.executable).resolve())
        with args.jj.open("rb") as executable:
            jj_hash = hashlib.file_digest(executable, "sha256").hexdigest()
        (output / "run.json").write_text(
            json.dumps(
                dict(
                    packages=args.packages,
                    repeats=args.repeats,
                    mount_control=args.mount_control,
                    umask_inherited=f"{args.ambient:04o}",
                    measurement_umask="0077",
                    euid=UID,
                    kernel=os.uname().release,
                    machine=os.uname().machine,
                    mount=run(["findmnt", "-no", "FSTYPE,OPTIONS", "-T", output]),
                    jj_version=run([args.jj, "--version"]),
                    jj_hash=jj_hash,
                    revisions={
                        key: (args.build / f"{key}-revision").read_text().strip()
                        for key in ("diff-dirs", "jw")
                    },
                    compiler=(args.build / "rustc.txt").read_text(),
                    binaries=(args.build / "sha256.txt").read_text(),
                    patches=(args.build / "patch-sha256.txt").read_text(),
                ),
                indent=2,
            )
            + "\n"
        )
        if args.only in ("authority", "all"):
            authority(args, output)
        if args.only in ("controls", "all"):
            controls(args, output)
        if args.only in ("timing", "all"):
            measurements(args, output)


if __name__ == "__main__":
    main()
