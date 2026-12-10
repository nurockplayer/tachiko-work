"""Write normalized core-kit tar streams and verify downloaded snapshot or versioned kit bytes."""

import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tarfile
import tempfile

MANIFEST = "core-kit/artifact-manifest.json"
DIRECTORIES = {"core-kit", "core-kit/host", "core-kit/notices", "core-kit/runtime"}
FILES = {
    MANIFEST,
    "core-kit/README.md",
    "core-kit/package.json",
    "core-kit/designer_runtime.wasm",
    *(f"core-kit/notices/{name}" for name in (
        "LICENSE-APACHE", "LICENSE-MIT", "THIRD_PARTY_LICENSES.md",
    )),
    *(f"core-kit/{module}.{ext}" for module in (
        "experimental-client", "experimental-client.worker", "host/project-transfer",
        "runtime/client", "runtime/interop-protocol", "runtime/protocol",
        "runtime/wasm-bridge", "runtime/worker-client", "runtime/worker-runtime",
    ) for ext in ("js", "d.ts")),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def pack(root):
    require({str(root), *(str(path) for path in root.rglob("*"))} == DIRECTORIES | FILES,
            "unexpected core-kit inventory")
    with tarfile.open(fileobj=sys.stdout.buffer, mode="w|", format=tarfile.USTAR_FORMAT) as tar:
        for name in sorted(DIRECTORIES | FILES):
            path = Path(name)
            source = path.lstat()
            member = tarfile.TarInfo(name)
            if name in DIRECTORIES:
                require(stat.S_ISDIR(source.st_mode), f"expected directory: {name}")
                member.type = tarfile.DIRTYPE
                member.mode = 0o755
                tar.addfile(member)
            else:
                require(stat.S_ISREG(source.st_mode) and source.st_nlink == 1,
                        f"expected unlinked regular file: {name}")
                member.mode = 0o644
                member.size = source.st_size
                with path.open("rb") as content:
                    tar.addfile(member, content)


def verify(archive, sha, smoke_digest=None):
    archive_digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    sidecar = archive.with_name(archive.name + ".sha256").read_bytes()
    prefix = f"{archive_digest}  {archive.name}\n".encode("ascii")
    manifest_line = re.fullmatch(rb"([0-9a-f]{64})  core-kit/artifact-manifest\.json\n",
                                 sidecar.removeprefix(prefix))
    # Versioned release kits carry the contracted one-line archive checksum;
    # per-SHA snapshots must also carry the manifest line.
    versioned = re.fullmatch(r"tachiko-core-kit-\d+\.\d+\.\d+\.tar\.gz", archive.name)
    require(sidecar == prefix if versioned else sidecar.startswith(prefix) and manifest_line,
            "invalid core-kit checksum sidecar")

    with tempfile.TemporaryDirectory() as scratch, tarfile.open(archive, mode="r:gz") as tar:
        members = tar.getmembers()
        require(len(members) == len(DIRECTORIES | FILES)
                and {item.name for item in members} == DIRECTORIES | FILES,
                "unexpected snapshot archive inventory")
        for item in members:
            expected = tarfile.DIRTYPE if item.name in DIRECTORIES else tarfile.REGTYPE
            require(item.type == expected, f"unexpected archive member type: {item.name}")
        tar.extractall(path=scratch, members=members, filter="data")
        manifest_digest = hashlib.sha256((Path(scratch) / MANIFEST).read_bytes()).hexdigest()
        require(versioned or manifest_digest.encode("ascii") == manifest_line[1],
                "manifest digest mismatch")
        require(smoke_digest is None or manifest_digest == smoke_digest,
                f"release smoke manifest digest mismatch: smoked {smoke_digest}, archive {manifest_digest}")
        verifier = Path(__file__).resolve().parents[2] / "tests/consumer-kit/seed/tests/kit.mjs"
        subprocess.run(["node", verifier], check=True, env={
            **os.environ, "WORK_CLIENT_KIT": str(Path(scratch) / "core-kit"),
            "WORK_CORE_COMMIT": sha,
        })


if __name__ == "__main__":
    if sys.argv[1] == "pack":
        pack(Path("core-kit"))
    else:
        verify(Path(sys.argv[2]), *sys.argv[3:])
