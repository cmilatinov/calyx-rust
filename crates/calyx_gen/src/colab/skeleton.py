# Gives a person a skeleton with SkinTokens, which runs beside ComfyUI in an environment of
# its own, since it needs other versions of the same packages.
SKINTOKENS = "/content/skintokens"
PYTHON = SKINTOKENS + "/.venv/bin/python"

# PyTorch's own attention in place of flash-attn, which takes long to build.
ATTENTION = '''import torch.nn.functional as F


def flash_attn_func(q, k, v, *args, **kwargs):
    q, k, v = (x.transpose(1, 2) for x in (q, k, v))
    return F.scaled_dot_product_attention(q, k, v).transpose(1, 2), None
'''

# The tool chooses at random and has no option for the seed.
SEEDED = """import runpy, sys, torch
torch.manual_seed(int(sys.argv.pop(1)))
runpy.run_path("demo.py", run_name="__main__")
"""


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
    if process.wait() != 0:
        raise RuntimeError(f"{command[0]} failed\n" + "".join(said[-30:]))


def set_up_skeleton():
    with ThreadPoolExecutor(8) as workers:
        list(workers.map(download, JOB["skeleton_files"]))
    archive = "/content/downloads/SkinTokens.tar.gz"
    outside(["tar", "xzf", archive, "-C", SKINTOKENS, "--strip-components", "1"])
    with open(SKINTOKENS + "/flash_attn_interface.py", "w") as file:
        file.write(ATTENTION)
    model = SKINTOKENS + "/src/model/tokenrig.py"
    with open(model) as file:
        text = file.read()
    with open(model, "w") as file:
        file.write(text.replace("flash_attention_2", "sdpa"))
    # Blender, which reads and writes the files, needs them.
    libraries = "libxkbcommon0 libsm6 libxi6 libxxf86vm1 libxfixes3 libgl1"
    outside(["apt-get", "install", "-y", "-qq", *libraries.split()])
    with open(SKINTOKENS + "/packages.txt", "w") as file:
        file.write(JOB["packages"])
    outside(["pip", "install", "-q", "uv"])
    outside(["uv", "venv", "-q", "--clear", "--python", "3.11", SKINTOKENS + "/.venv"])
    outside([
        "uv", "pip", "install", "-q", "--python", PYTHON, "--no-deps", "-r",
        SKINTOKENS + "/packages.txt", "--index-strategy", "unsafe-best-match",
        "--extra-index-url", "https://download.pytorch.org/whl/cu128",
    ])


def skeleton():
    # ComfyUI keeps its models on the GPU.
    body = json.dumps({"unload_models": True, "free_memory": True}).encode()
    header = {"Content-Type": "application/json"}
    urllib.request.urlopen(urllib.request.Request(SERVER + "/free", body, header), timeout=60)
    if os.path.exists(JOB["skinned"]):
        os.remove(JOB["skinned"])
    outside(
        [
            PYTHON, "-c", SEEDED, str(JOB["seed"]), "--input", JOB["object"], "--output",
            JOB["skinned"], "--use_transfer",
        ],
        cwd=SKINTOKENS,
    )
    if not os.path.exists(JOB["skinned"]):
        raise RuntimeError("SkinTokens wrote no skeleton")
