# Restores the light of a sky with UniHDR, a model on top of Qwen-Image-Edit. It runs in an
# environment of its own, since it needs other versions of the notebook's packages.
UNIHDR = "/content/unihdr"
UNIHDR_PYTHON = UNIHDR + "/.venv/bin/python"

# The model has 40 GB, so its blocks take turns on the GPU, and what reads the prompt runs on
# the processor.
RESTORE = '''import gc, json, sys, time
import cv2, diffusers, torch, unihdr
import diffusers.pipelines.qwenimage.pipeline_qwenimage_edit_plus as edit
import torch.nn.functional as F
from PIL import Image
from torch.nn.attention import SDPBackend, sdpa_kernel
from unihdr import pipeline as wording

base, weights, picture, description, seed, sky = json.loads(sys.argv[1])
started = time.time()


def say(text):
    print(f"[{time.time() - started:.0f} s] {text}", flush=True)


linear, attention = F.linear, F.scaled_dot_product_attention


def linear_in_halves(x, weight, bias=None):
    # A number of this format is at most 65504, so the largest ones are made smaller.
    if not x.is_cuda or x.dtype != torch.bfloat16:
        return linear(x, weight, bias)
    scale = (x.abs().amax().float() / 8).clamp(min=1)
    made = linear((x.float() / scale).half(), weight.half()).float() * scale
    return (made if bias is None else made + bias).to(x.dtype)


def attention_in_halves(query, key, value, attn_mask=None, **options):
    if not query.is_cuda or query.dtype != torch.bfloat16:
        return attention(query, key, value, attn_mask=attn_mask, **options)
    if attn_mask is not None and attn_mask.is_floating_point():
        attn_mask = attn_mask.half()
    # The plain one needs 25 GB.
    with sdpa_kernel(SDPBackend.EFFICIENT_ATTENTION):
        made = attention(query.half(), key.half(), value.half(), attn_mask=attn_mask, **options)
    return made.to(query.dtype)


# A T4 only imitates the number format of the model, which is many times slower.
if not torch.cuda.is_bf16_supported(including_emulation=False):
    F.linear, F.scaled_dot_product_attention = linear_in_halves, attention_in_halves

image = cv2.resize(unihdr.read_ldr(picture), wording.PANO_HW[::-1], interpolation=cv2.INTER_AREA)
prompt = " ".join([wording.TASK, wording.PANORAMA, *description.split()])
Pipeline = diffusers.QwenImageEditPlusPipeline
reader = Pipeline.from_pretrained(base, transformer=None, vae=None, torch_dtype=torch.bfloat16)
width, height = edit.calculate_dimensions(edit.CONDITION_IMAGE_SIZE, image.shape[1] / image.shape[0])[:2]
shown = reader.image_processor.resize(Image.fromarray(image), height, width)
with torch.no_grad():
    read = reader.encode_prompt(image=[shown], prompt=prompt, device="cpu")
read = [part.to("cuda") if torch.is_tensor(part) else part for part in read]
del reader
gc.collect()
say("read the prompt")

# UniHDR's loader puts everything on the GPU at once.
load, to = Pipeline.from_pretrained, Pipeline.to
Pipeline.from_pretrained = lambda *a, **options: load(*a, text_encoder=None, **options)
Pipeline.to = lambda pipeline, device: pipeline
pipeline = unihdr.load_pipeline(
    base, weights + "/unihdr_lora.safetensors", weights + "/unihdr_decoder.safetensors", "cpu"
)
Pipeline.to = to
Pipeline._execution_device = property(lambda pipeline: torch.device("cuda"))
pipeline.vae.to("cuda")
pipeline.encode_prompt = lambda *a, **options: read
transformer = pipeline.transformer
transformer.enable_group_offload(
    onload_device=torch.device("cuda"), offload_device=torch.device("cpu"),
    offload_type="block_level", num_blocks_per_group=4,
)
# UniHDR makes its noise where the first weights are, and those are on the processor now.
type(transformer).device = property(lambda model: torch.device("cuda"))
transformer.register_forward_hook(lambda *a: say("one more pass"))
decode = pipeline.vae.decoder.forward


def decode_alone(*a, **options):
    # Between two passes some blocks stay on the GPU, and the decoder needs all of it.
    for part in [*transformer.parameters(), *transformer.buffers()]:
        part.data = part.data.cpu()
    gc.collect()
    torch.cuda.empty_cache()
    return decode(*a, **options)


pipeline.vae.decoder.forward = decode_alone
say("loaded the model")
light, found = unihdr.reconstruct(pipeline, image, panorama=True, caption=description, seed=seed)
del found["log2_curve"]
say(f"{found}, brightest {light.max()}, {torch.cuda.max_memory_allocated() / 1e9:.1f} GB")
unihdr.write_exr(sky, light)
'''


def set_up_sky():
    with ThreadPoolExecutor(8) as workers:
        list(workers.map(download, JOB["files"]))
    os.makedirs(UNIHDR, exist_ok=True)
    archive = "/content/downloads/UniHDR.tar.gz"
    outside(["tar", "xzf", archive, "-C", UNIHDR, "--strip-components", "1"])
    with open(UNIHDR + "/packages.txt", "w") as file:
        file.write(JOB["packages"])
    outside(["pip", "install", "-q", "uv"])
    outside(["uv", "venv", "-q", "--clear", "--python", "3.12", UNIHDR + "/.venv"])
    outside([
        "uv", "pip", "install", "-q", "--python", UNIHDR_PYTHON, "--no-deps", "-r",
        UNIHDR + "/packages.txt", "--index-strategy", "unsafe-best-match",
        "--extra-index-url", "https://download.pytorch.org/whl/cu128",
    ])


def sky():
    if os.path.exists(JOB["sky"]):
        os.remove(JOB["sky"])
    settings = ["/content/qwen_image_edit", "/content/unihdr_weights"] + [
        JOB[name] for name in ("picture", "description", "seed", "sky")
    ]
    os.environ["PYTORCH_CUDA_ALLOC_CONF"] = "expandable_segments:True"
    # The model needs most of the machine's memory, and ComfyUI keeps much of it after its work.
    stop_server()
    try:
        outside([UNIHDR_PYTHON, "-c", RESTORE, json.dumps(settings)], cwd=UNIHDR)
    finally:
        # The next item on this machine may need it.
        if os.path.isdir(COMFY):
            start_server()
    if not os.path.exists(JOB["sky"]):
        raise RuntimeError("UniHDR wrote no sky")
