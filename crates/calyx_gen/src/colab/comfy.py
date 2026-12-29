# Runs ComfyUI on the rented machine. `calyx_gen` puts the settings of the job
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

COMFY = "/content/ComfyUI"
SERVER = "http://127.0.0.1:8188"
LOG = "/content/comfy.log"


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


def set_up():
    """Installs ComfyUI and the models, and starts the server."""
    program = next(file for file in JOB["files"] if file["path"].endswith("ComfyUI.zip"))
    download(program)
    if not os.path.isdir(COMFY):
        with zipfile.ZipFile("/content/" + program["path"]) as archive:
            root = archive.namelist()[0].split("/")[0]
            archive.extractall("/content/unpacked")
        shutil.move("/content/unpacked/" + root, COMFY)
    with ThreadPoolExecutor(8) as workers:
        pip = workers.submit(
            subprocess.run,
            ["pip", "install", "-q", "-r", COMFY + "/requirements.txt"],
            check=True,
        )
        list(workers.map(download, JOB["files"]))
        pip.result()
    for file in JOB["files"]:
        if file["path"].startswith("models/"):
            place = f"{COMFY}/{file['path']}"
            os.makedirs(os.path.dirname(place), exist_ok=True)
            if not os.path.exists(place):
                os.symlink("/content/" + file["path"], place)
    start_server()


def start_server():
    # One that runs does not know models that were added later.
    subprocess.run(["pkill", "-f", "main.py --listen 127.0.0.1"])
    time.sleep(2)
    subprocess.Popen(
        ["python3", "main.py", "--listen", "127.0.0.1", "--port", "8188"],
        cwd=COMFY,
        stdout=open(LOG, "w"),
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    for _ in range(120):
        time.sleep(2)
        try:
            ask("/object_info")
            return
        except OSError:
            pass
    raise RuntimeError("ComfyUI did not start\n" + open(LOG).read()[-3000:])


def ask(path, body=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(SERVER + path, data, {"Content-Type": "application/json"})
    try:
        return json.load(urllib.request.urlopen(request, timeout=60))
    except urllib.error.HTTPError as error:
        raise RuntimeError("ComfyUI refused it: " + error.read().decode()[:3000]) from None


class Graph:
    """The nodes of a ComfyUI workflow. A node's input is a value or an output
    of another node: `(node, number)`."""

    def __init__(self):
        self.nodes = {}

    def add(self, kind, **inputs):
        name = str(len(self.nodes) + 1)
        inputs = {
            key: list(value) if isinstance(value, tuple) else value
            for key, value in inputs.items()
        }
        self.nodes[name] = {"class_type": kind, "inputs": inputs}
        return name

    def run(self):
        """Runs the workflow to its end and gives the files it wrote."""
        prompt = ask("/prompt", {"prompt": self.nodes})["prompt_id"]
        started = time.time()
        while prompt not in (history := ask("/history/" + prompt)):
            time.sleep(2)
            # Colab takes a script that prints nothing for a stuck one.
            print(f"{time.time() - started:.0f} s", flush=True)
        status = history[prompt]["status"]
        if status["status_str"] != "success":
            errors = [text for kind, text in status["messages"] if kind == "execution_error"]
            reasons = [f"{e['node_type']}: {e['exception_message']}" for e in errors]
            raise RuntimeError("ComfyUI failed: " + "; ".join(reasons))
        return [
            f"{COMFY}/output/{file['subfolder']}/{file['filename']}"
            for output in history[prompt]["outputs"].values()
            for files in output.values()
            if isinstance(files, list)
            for file in files
            if isinstance(file, dict) and "filename" in file
        ]
