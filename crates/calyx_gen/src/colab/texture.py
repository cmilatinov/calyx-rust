# Enlarges a tiling picture with SeedVR2 and makes its maps with Comfy Tatami. The settings
# of the samplers are those of ComfyUI's own workflows.
from PIL import Image

# How much of the opposite edge the enlarger sees around the picture, so that the result
# still tiles.
AROUND = 128

# Each map with its conditioning, its decoder and how its values are turned into an image.
MAPS = {
    "roughness": ("albedo", "albedo", None),
    "occlusion": ("depth", "depth_log_stage2", None),
    "height": ("depth", "depth_log_stage2", "depth"),
    "normal": ("normals", "normals", "normals"),
}


def enlarge(picture, enlarged):
    """Writes `picture` with twice its width and height to `enlarged`."""
    image = Image.open(picture).convert("RGB")
    width, height = image.size
    around = Image.new("RGB", (width + 2 * AROUND, height + 2 * AROUND))
    for x in (-1, 0, 1):
        for y in (-1, 0, 1):
            around.paste(image, (AROUND + x * width, AROUND + y * height))
    around.save(COMFY + "/input/calyx_around.png")
    graph = Graph()
    add = graph.add
    image = add("LoadImage", image="calyx_around.png")
    larger = add(
        "ImageScale", image=(image, 0), upscale_method="lanczos", width=around.width * 2,
        height=around.height * 2, crop="disabled",
    )
    ready = add("SeedVR2Preprocess", resized_images=(larger, 0))
    vae = add("VAELoader", vae_name="seedvr2_ema_vae_fp16.safetensors")
    latent = add("VAEEncode", pixels=(ready, 0), vae=(vae, 0))
    model = add(
        "UNETLoader", unet_name="seedvr2_7b_int8_convrot.safetensors", weight_dtype="default"
    )
    seen = add("SeedVR2Conditioning", model=(model, 0), vae_conditioning=(latent, 0))
    latent = add(
        "KSampler", model=(model, 0), positive=(seen, 0), negative=(seen, 1),
        latent_image=(latent, 0), seed=1, steps=1, cfg=1.0, sampler_name="euler",
        scheduler="simple", denoise=1.0,
    )
    image = add("VAEDecode", samples=(latent, 0), vae=(vae, 0))
    image = add(
        "SeedVR2PostProcessing", images=(image, 0), original_resized_images=(larger, 0),
        color_correction_method="lab",
    )
    add("SaveImage", images=(image, 0), filename_prefix="calyx_large")
    [file] = graph.run()
    image = Image.open(file).convert("RGB")
    # With some number formats the enlarger gives an even picture and no error.
    if max(high - low for low, high in image.getextrema()) < 16:
        raise RuntimeError("SeedVR2 gave an empty picture")
    cut = 2 * AROUND
    image.crop((cut, cut, cut + 2 * width, cut + 2 * height)).save(enlarged)


def make_maps(enlarged, outputs):
    """Writes the map of each name in `MAPS` to its path in `outputs`."""
    shutil.copy(enlarged, COMFY + "/input/calyx_enlarged.png")
    [conditioning] = ask("/object_info/ConditioningLoader")["ConditioningLoader"]["input"][
        "required"
    ]
    graph = Graph()
    add = graph.add
    image = add("LoadImage", image="calyx_enlarged.png")
    model = add(
        "UNETLoader", unet_name="qwen_image_edit_2509_int8_convrot.safetensors",
        weight_dtype="default",
    )
    model = add("SeamlessTiling", model=(model, 0), tile_x=True, tile_y=True)
    model = add(
        "ModelSamplingAuraFlow", model=(model, 0), shift=1.73, sampling="img_to_img_velocity"
    )
    noise = add("DisableNoise")
    sampler = add("KSamplerSelect", sampler_name="euler")
    sigmas = add("ManualSigmas", sigmas="0.5, 0")
    for name, (seen, decoder, values) in MAPS.items():
        lora = "ao" if name == "occlusion" else name
        own = add(
            "LoraLoaderModelOnly", model=(model, 0), strength_model=1.0,
            lora_name=f"comfy_tatami_{lora}.safetensors",
        )
        seen = add(
            "ConditioningLoader", **{conditioning: f"marigold_v2_{seen}_conditioning.safetensors"}
        )
        vae = add("VAELoader", vae_name=f"marigold_v2_{decoder}_vae.safetensors")
        vae = add("SeamlessTilingVAE", vae=(vae, 0), tile_x=True, tile_y=True)
        latent = add("VAEEncode", pixels=(image, 0), vae=(vae, 0))
        guider = add("BasicGuider", model=(own, 0), conditioning=(seen, 0))
        latent = add(
            "SamplerCustomAdvanced", noise=(noise, 0), guider=(guider, 0), sampler=(sampler, 0),
            sigmas=(sigmas, 0), latent_image=(latent, 0),
        )
        made = add("VAEDecode", samples=(latent, 0), vae=(vae, 0))
        if values:
            made = add("MarigoldV2PostProcess", image=(made, 0), prediction=values)
        # Steps of 8 bits would show in the light on a height map.
        add(
            "SaveImageAdvanced", images=(made, 0), filename_prefix="calyx_" + name,
            **{
                "format": "png",
                "format.bit_depth": "16-bit" if name == "height" else "8-bit",
                "format.input_color_space": "sRGB",
                "format.channels": "auto",
            },
        )
    written = graph.run()
    for name in MAPS:
        [file] = [file for file in written if os.path.basename(file).startswith("calyx_" + name)]
        shutil.copy(file, outputs[name])


# The enlarger's decoder gives an empty picture in the number format that ComfyUI chooses.
start_server("--bf16-vae")
try:
    enlarge(JOB["picture"], JOB["outputs"]["color"])
finally:
    # The next item on this machine needs the usual format, also after an error.
    start_server()
make_maps(JOB["outputs"]["color"], JOB["outputs"])
