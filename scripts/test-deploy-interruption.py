"""Interrupt a private STAR upload after its journal is durable, then repeat."""
from pathlib import Path
import hashlib
import shutil
import subprocess
import sys
import tempfile
import time

def tree(path):
    return {p.relative_to(path): hashlib.sha256(p.read_bytes()).digest()
            for p in path.rglob("*") if p.is_file()}

agent = Path(sys.argv[1]).resolve(strict=True)
sample = Path(sys.argv[2]).resolve(strict=True)
assert sample.suffix.lower() == ".ytd"
with tempfile.TemporaryDirectory(prefix="star-interrupt-") as tmp:
    root = Path(tmp)
    local, remote = root / "local", root / "pack"
    for folder in (local, remote):
        folder.mkdir()
        (folder / "fxmanifest.lua").write_text("fx_version 'cerulean'")
    original = tree(remote)
    data = sample.read_bytes()
    # Distinct blobs exercise file-level resumption. Never use these in game.
    for i in range(96):
        (local / f"part-{i}.ytd").write_bytes(data + bytes([i]))
    command = [agent, "stage", local, remote]
    queue = root / ".star-deploy-pack"
    upload = subprocess.Popen(command, stdout=subprocess.DEVNULL)
    try:
        until = time.monotonic() + 45
        while upload.poll() is None and time.monotonic() < until:
            blobs = [p for p in queue.glob("*/*") if len(p.name) == 64]
            if len(blobs) >= 3:
                upload.kill()
                upload.wait()
                break
            time.sleep(.005)
        else:
            raise RuntimeError("Missed interruption window")
    finally:
        if upload.poll() is None:
            upload.kill()
            upload.wait()
    assert tree(remote) == original
    first = blobs[0]
    stamp = first.stat().st_mtime_ns
    subprocess.run([agent, "prestart", remote], check=True)
    assert tree(remote) == original
    subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
    assert first.stat().st_mtime_ns == stamp
    assert tree(remote) == original
    subprocess.run([agent, "prestart", remote], check=True)
    assert tree(remote) == tree(local)
    subprocess.run([agent, "rollback", remote], check=True)
    assert tree(remote) == original
    print("Interrupted upload, startup with old pack, verified reuse, activation and rollback passed")

