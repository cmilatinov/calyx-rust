# Makes a sound with MOSS-SoundEffect, which runs in an environment of its own, since it
# needs other versions of the notebook's packages.
MOSS = "/content/moss"
MOSS_MODEL = "/content/moss_model"
MOSS_PYTHON = MOSS + "/.venv/bin/python"

# In a process of its own, since memory is left behind after each sound.
GENERATE = """import json, sys
import soundfile, torch
from moss_soundeffect_v2 import MossSoundEffectPipeline

model, prompt, seed, seconds, steps, guidance, output = json.loads(sys.argv[1])
pipeline = MossSoundEffectPipeline.from_pretrained(
    model, torch_dtype=torch.bfloat16, device="cuda"
)
engine = pipeline.engine
decode = engine.vae.decode


def decode_alone(latents):
    # The other models have done their part, and all of them together do not fit in 16 GB.
    engine.dit.to("meta")
    engine.text_encoder.to("meta")
    torch.cuda.empty_cache()
    return decode(latents)


engine.vae.decode = decode_alone
sound = pipeline(
    prompt=prompt, seconds=seconds, seed=seed, num_inference_steps=steps, cfg_scale=guidance
)
sound = sound[0].float().cpu().numpy().T
soundfile.write(output, sound, pipeline.sample_rate, subtype="PCM_16")
"""


def set_up_sound():
    with ThreadPoolExecutor(8) as workers:
        list(workers.map(download, JOB["files"]))
    os.makedirs(MOSS, exist_ok=True)
    archive = "/content/downloads/MOSS-TTS.tar.gz"
    outside(["tar", "xzf", archive, "-C", MOSS, "--strip-components", "1"])
    with open(MOSS + "/packages.txt", "w") as file:
        file.write(JOB["packages"])
    outside(["pip", "install", "-q", "uv"])
    outside(["uv", "venv", "-q", "--clear", "--python", "3.12", MOSS + "/.venv"])
    outside([
        "uv", "pip", "install", "-q", "--python", MOSS_PYTHON, "--no-deps", "-r",
        MOSS + "/packages.txt", "--index-strategy", "unsafe-best-match",
        "--extra-index-url", "https://download.pytorch.org/whl/cu128",
    ])


def sound():
    free_gpu()
    if os.path.exists(JOB["sound"]):
        os.remove(JOB["sound"])
    settings = [MOSS_MODEL] + [
        JOB[name] for name in ("prompt", "seed", "seconds", "steps", "guidance", "sound")
    ]
    # Compiling the model takes minutes, which one sound does not win back.
    os.environ["TORCHDYNAMO_DISABLE"] = "1"
    outside([MOSS_PYTHON, "-c", GENERATE, json.dumps(settings)], cwd=MOSS)
    if not os.path.exists(JOB["sound"]):
        raise RuntimeError("MOSS-SoundEffect wrote no sound")
