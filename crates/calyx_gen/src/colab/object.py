# Makes a textured object from an image with TRELLIS.2, or a person with SDForcer, which was
# made from it. The settings of the samplers are those of ComfyUI's own workflows.


def workflow(image, seed):
    graph = Graph()
    add = graph.add
    # `None` for a prop.
    view = JOB["view"]

    image = add("LoadImage", image=image)
    remover = add("LoadBackgroundRemovalModel", bg_removal_name="birefnet.safetensors")
    mask = add("RemoveBackground", bg_removal_model=(remover, 0), image=(image, 0))
    cut_out = add(
        "ImageCropToMask", images=(image, 0), masks=(mask, 0), width=1024, height=1024,
        pad_factor=1.1, grow_mask=0, background="#000000",
    )
    outline = add("MaskToImage", mask=(mask, 0))
    add("SaveImage", images=(outline, 0), filename_prefix="calyx_outline")
    eyes = add("CLIPVisionLoader", clip_name="dino_v3_L_naf_fp32.safetensors")
    if view is None:
        seen = add("Trellis2Conditioning", clip_vision_model=(eyes, 0), image=(cut_out, 0))
    else:
        seen = add(
            "Pixal3DConditioning", clip_vision_model=(eyes, 0), image=(cut_out, 0),
            camera_angle_x=view,
        )
    model, shape_vae, texture_vae = JOB["models"]
    model = add("UNETLoader", unet_name=model, weight_dtype="default")
    shape_vae = add("VAELoader", vae_name=shape_vae)
    texture_vae = add("VAELoader", vae_name=texture_vae)

    def guided(start, rescale):
        """The model with its guidance off for the last part of the steps."""
        late = add("CFGOverride", model=(model, 0), cfg=1.0, start_percent=start, end_percent=1.0)
        return add("RescaleCFG", model=(late, 0), multiplier=rescale)

    def sample(model, stage, steps, cfg, scheduler, seed, latent=None):
        return add(
            "KSampler", model=(model, 0), positive=(stage, 0), negative=(stage, 1),
            latent_image=latent or (stage, 2), seed=seed, steps=steps, cfg=cfg,
            sampler_name="euler", scheduler=scheduler, denoise=1.0,
        )

    # Which parts of space the object fills.
    rough = add("ModelSamplingSD3", model=(guided(0.667, 0.7), 0), shift=5.0)
    empty = add("EmptyTrellis2LatentStructure", batch_size=1)
    filled = sample(rough, seen, 12, 7.5, "normal", seed, latent=(empty, 0))
    filled = add(
        "VaeDecodeStructureTrellis2", samples=(filled, 0), vae=(shape_vae, 0), resolution="32"
    )

    # Its shape, first at a low and then at the full resolution.
    shaper = guided(0.769, 0.5)
    low = add("Trellis2ShapeStage", positive=(seen, 0), negative=(seen, 1), voxel=(filled, 0))
    shape = sample(shaper, low, 20, 7.5, "normal", seed)
    high = add(
        "Trellis2UpsampleStage", positive=(low, 0), negative=(low, 1), shape_latent=(shape, 0),
        vae=(shape_vae, 0), target_resolution=JOB["resolution"],
    )
    shape = sample(shaper, high, 12, 7.5, "simple", seed)
    dense = add("VaeDecodeShapeTrellis", samples=(shape, 0), vae=(shape_vae, 0))

    # Its colors.
    painted = add(
        "Trellis2TextureStage", positive=(high, 0), negative=(high, 1), shape_latent=(shape, 0)
    )
    if view is None:
        colors = sample(model, painted, 12, 1.0, "normal", seed + 1)
    else:
        # The picture guides the colors, as skin without shine.
        side = {"width": 1024, "height": 1024, "batch_size": 1}
        metallic = add("EmptyImage", color=0, **side)
        roughness = add("EmptyImage", color=0xB3B3B3, **side)
        guided_by = add(
            "Trellis2TextureGuide", positive=(painted, 0), negative=(painted, 1),
            latent=(painted, 2), mesh=(dense, 0), vae=(texture_vae, 0), albedo=(cut_out, 0),
            metallic=(metallic, 0), roughness=(roughness, 0), mask=(cut_out, 1),
            rays_per_pixel=2, shell_voxels=2,
        )
        colors = sample(model, guided_by, 20, 1.0, "normal", seed + 1)
        colors = add(
            "Trellis2TextureGuideReencode", positive=(guided_by, 0), samples=(colors, 0),
            shape_subdivides=(dense, 1), vae=(texture_vae, 0), reencode_rounds=3,
        )
    colors = add(
        "VaeDecodeTextureTrellis", samples=(colors, 0), vae=(texture_vae, 0),
        shape_subdivides=(dense, 1),
    )

    # A closed mesh with few triangles, and the colors and details baked onto it.
    closed = add(
        "RemeshMesh", mesh=(dense, 0), resolution=JOB["remesh"], sign_mode="solid", band=1.0,
        project_back=0.0, fix_poles=False, smooth_iters=JOB["smooth"], drop_small_components=0.01,
        precluster_max_verts=20000000,
        **{"sign_mode.fill": 20.0, "sign_mode.qef": False},
    )
    mesh = add(
        "DecimateMesh", mesh=(closed, 0), target_face_count=JOB["triangles"],
        placement_mode="midpoint",
    )
    mesh = add("MeshSmoothNormals", mesh=(mesh, 0), crease_angle=180.0)
    mesh = add(
        "UnwrapMesh", mesh=(mesh, 0), segmenter="pec", resolution=JOB["texture"], padding=1,
        weld_distance=0.0002,
    )
    baked = add(
        "BakeTextureFromVoxel", mesh=(mesh, 0), voxel_colors=(colors, 0),
        reference_mesh=(dense, 0), texture_size=JOB["texture"],
    )
    details = {}
    # Where hair or a collar lies close over skin, it would show the wrong one of the two.
    if view is None:
        normals = add(
            "BakeNormalMapFromMesh", low_poly=(mesh, 0), high_poly=(closed, 0),
            resolution=JOB["texture"], cage_distance=0.05, ignore_backfaces=True,
        )
        details["normal_map"] = (normals, 0)
    occlusion = add(
        "BakeAmbientOcclusion", low_poly=(mesh, 0), high_poly=(closed, 0), resolution=1024,
        samples=64, max_distance=0.71, strength=1.0, bias=0.01,
    )
    mesh = add(
        "ApplyTextureToMesh", mesh=(mesh, 0), base_color=(baked, 0), metallic=(baked, 1),
        roughness=(baked, 2), occlusion=(occlusion, 0), **details,
    )
    mesh = add("MeshSmoothNormals", mesh=(mesh, 0), crease_angle=180.0)
    add("SaveGLB", mesh=(mesh, 0), filename_prefix="3d/calyx")
    return graph


# ComfyUI reads images only from its own folder.
shutil.copy(JOB["image"], COMFY + "/input/calyx.png")
written = workflow("calyx.png", JOB["seed"]).run()
for ending, path in ((".glb", JOB["object"]), (".png", JOB["outline"])):
    [file] = [file for file in written if file.endswith(ending)]
    # ComfyUI does not write a file again that it made before, such as the outline of the
    # same image with another seed.
    shutil.copy(file, path)
