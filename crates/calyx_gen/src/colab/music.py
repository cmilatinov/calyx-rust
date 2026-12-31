# Makes music without a singer with ACE-Step. The settings of the sampler are those of
# ComfyUI's own workflow.
import soundfile


def music():
    graph = Graph()
    add = graph.add
    seconds, seed = float(JOB["seconds"]), JOB["seed"]
    model = add(
        "UNETLoader", unet_name="acestep_v1.5_xl_sft_bf16.safetensors", weight_dtype="default"
    )
    model = add("ModelSamplingAuraFlow", model=(model, 0), shift=3.0)
    vae = add("VAELoader", vae_name="ace_1.5_vae.safetensors")
    readers = add(
        "DualCLIPLoader", clip_name1="qwen_0.6b_ace15.safetensors",
        clip_name2="qwen_4b_ace15.safetensors", type="ace", device="default",
    )
    words = add(
        "TextEncodeAceStepAudio1.5", clip=(readers, 0), tags=JOB["prompt"],
        lyrics="[Instrumental]", seed=seed, bpm=JOB["bpm"], duration=seconds, timesignature="4",
        language="en", keyscale=JOB["key"], generate_audio_codes=True, cfg_scale=2.0,
        temperature=0.85, top_p=0.9, top_k=0, min_p=0.0,
    )
    nothing = add("ConditioningZeroOut", conditioning=(words, 0))
    empty = add("EmptyAceStep1.5LatentAudio", seconds=seconds, batch_size=1)
    latent = add(
        "KSampler", model=(model, 0), positive=(words, 0), negative=(nothing, 0),
        latent_image=(empty, 0), seed=seed, steps=50, cfg=7.0, sampler_name="euler",
        scheduler="simple", denoise=1.0,
    )
    made = add("VAEDecodeAudio", samples=(latent, 0), vae=(vae, 0))
    add("SaveAudio", audio=(made, 0), filename_prefix="calyx_music")
    [file] = graph.run()
    samples, rate = soundfile.read(file)
    if rate != 48000:
        raise RuntimeError(f"ACE-Step made music with a rate of {rate}")
    soundfile.write(JOB["music"], samples, rate, subtype="PCM_16")


music()
