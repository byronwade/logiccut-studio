"""Self-contained glTF export for freshly regenerated, local Studio shots."""


def export_materials(obj):
    # Encode tint into the scan colors and keep base color maps directly
    # connected. Native Blender shader graphs are richer than glTF PBR.
    import numpy as np

    mesh = obj.data
    colors = mesh.color_attributes.get("Scan color")
    if colors:
        count = len(colors.data)
        data = np.empty(count * 4, dtype="f")
        colors.data.foreach_get("color", data)
        data.reshape((-1, 4))[:, :3] *= np.asarray(
            mesh.materials[0].diffuse_color[:3], dtype="f"
        )
        colors.data.foreach_set("color", data)
        index = mesh.color_attributes.find(colors.name)
        mesh.color_attributes.active_color_index = index
        mesh.color_attributes.render_color_index = index
    for material in mesh.materials:
        tree = material.node_tree
        shader = next(
            n for n in tree.nodes if n.type in {"BSDF_PRINCIPLED", "EMISSION"}
        )
        slot = shader.inputs["Color" if shader.type == "EMISSION" else "Base Color"]
        for link in list(slot.links):
            tree.links.remove(link)
        slot.default_value = (1.0, 1.0, 1.0, 1.0)
        image = next((n for n in tree.nodes if n.type == "TEX_IMAGE"), None)
        if image:
            for link in list(image.inputs["Vector"].links):
                tree.links.remove(link)
            tree.links.new(image.outputs["Color"], slot)


def export_scene_glb():
    # No Blender file is opened in this path. The host regenerates from
    # typed data with checked model and dialogue identities.
    if JOB.get("artist") or bpy.data.libraries or bpy.data.texts or not allow_glb():
        raise ValueError("Use a generated mesh scene.")
    sc.frame_set(1)
    for obj in list(sc.objects):
        if obj.type in {"FONT", "CURVE", "SURFACE"}:
            select(obj)
            bpy.ops.object.convert(target="MESH")
            obj = bpy.context.object
        if obj.type != "MESH":
            continue
        if "LogicCut model" in obj:
            export_materials(obj)
        if obj.data.shape_keys:
            continue
        # Apply decorative geometry only. Retain skin weights and bones,
        # and keep face morph targets on their original topology.
        for modifier in list(obj.modifiers):
            if modifier.type == "ARMATURE":
                break
            select(obj)
            bpy.ops.object.modifier_apply(modifier=modifier.name)
    clear_selection()
    sc.frame_set(1)
    bpy.context.view_layer.update()
    if not hasattr(bpy.ops.export_scene, "gltf"):
        import addon_utils

        addon_utils.enable("io_scene_gltf2", default_set=False, persistent=False)
    options = {
        "filepath": str(BASE / "scene.glb"),
        "check_existing": False,
        "export_format": "GLB",
        "export_image_format": "AUTO",
        "export_materials": "EXPORT",
        "export_vertex_color": "ACTIVE",
        "export_texcoords": True,
        "export_normals": True,
        "export_yup": True,
        "export_apply": False,
        "export_skins": True,
        "export_morph": True,
        "export_morph_animation": True,
        "export_cameras": True,
        "export_lights": False,
        "export_animations": True,
        "export_animation_mode": "SCENE",
        "export_anim_scene_split_object": False,
        "export_frame_range": True,
        "export_frame_step": 1,
        "export_force_sampling": True,
        "export_optimize_animation_size": False,
        "export_extras": False,
        "use_active_scene": True,
        "use_selection": False,
    }
    available = bpy.ops.export_scene.gltf.get_rna_type().properties
    required = {
        "export_format",
        "export_yup",
        "export_animation_mode",
        "export_animations",
        "export_skins",
        "export_cameras",
        "export_morph",
    }
    if not all(key in available for key in required):
        raise ValueError("The Blender glTF exporter needs an update.")
    if bpy.ops.export_scene.gltf(
        **{k: v for k, v in options.items() if k in available}
    ) != {"FINISHED"}:
        raise ValueError("The glTF exporter could not finish.")
