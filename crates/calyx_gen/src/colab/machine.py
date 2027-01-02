# What every job on the rented machine uses. `calyx_gen` puts the settings of the job
# in front of this as `JOB`.
import hashlib
import os
import shutil
import subprocess
import time
import urllib.error
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor

SERVER = "http://127.0.0.1:8188"


def download(file):
    """Downloads a file to its path in /content, unless it is there."""
    path = "/content/" + file["path"]
    if os.path.exists(path):
        return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    subprocess.run(["curl", "-sSfL", "--retry", "5", "-o", path + ".part", file["url"]], check=True)
    with open(path + ".part", "rb") as part:
        found = hashlib.file_digest(part, "sha256").hexdigest()
    if found != file["sha256"]:
        raise RuntimeError(f"{file['url']} has the hash {found}")
    os.rename(path + ".part", path)
    print("downloaded", file["path"], flush=True)


def outside(command, **options):
    """Runs a command that must not see the packages of this notebook."""
    hidden = ("UV_SYSTEM_PYTHON", "PYTHONPATH", "MPLBACKEND")
    environment = {key: value for key, value in os.environ.items() if key not in hidden}
    process = subprocess.Popen(
        command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace",
        env=environment, **options,
    )
    said = []
    for line in process.stdout:
        said.append(line)
        # Colab takes a script that prints nothing for a stuck one.
        print(line.rstrip()[-200:], flush=True)
    # A program that Linux ended, for example since the memory was full, says nothing itself.
    if (code := process.wait()) != 0:
        raise RuntimeError(f"{command[0]} failed\n" + "".join(said[-30:]) + f"exit code {code}")


def free_gpu():
    """Makes ComfyUI, when it runs, take its models off the GPU."""
    body = json.dumps({"unload_models": True, "free_memory": True}).encode()
    header = {"Content-Type": "application/json"}
    try:
        urllib.request.urlopen(urllib.request.Request(SERVER + "/free", body, header), timeout=60)
    except urllib.error.URLError as error:
        if not isinstance(error.reason, ConnectionRefusedError):
            raise
