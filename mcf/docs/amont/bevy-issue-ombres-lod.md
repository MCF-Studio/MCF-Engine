# Issue Bevy à préparer (NON publiée) — ombres directionnelles et `VisibilityRange`

État : texte prêt, **ne pas publier** sans l'accord d'Aroun (dépôt privé, compte à choisir). Trouvé par Engine,
E3, 2026-12-15. Contournement en place dans l'éditeur : `ShadowLodOrigin` sur la caméra 3D (`camera.rs`).
Correction appliquée dans le fork (`[bevy-patch]`, C-2026-12-15-E7, liste : `patchs-bevy.md`) ; le contournement
reste en place (sécurité).

---

**Title:** Directional light shadow views use the wrong LOD position for `VisibilityRange` when several cameras exist

**Bevy version:** 0.20.1 (code also present on `main` at the time of writing).

**What happened**

Meshes with a `VisibilityRange` cast no directional shadows when the app has more than one camera rendering to
the window. Meshes without `VisibilityRange` cast shadows normally.

**Cause**

In `bevy_render/src/view/mod.rs`, `prepare_view_uniforms` picks the LOD position of a directional shadow view
from the camera that owns it:

```rust
match extracted_view
    .retained_view_entity
    .auxiliary_entity
    .and_then(|entity| views.get(*entity).ok())
```

`auxiliary_entity` is a `MainEntity` (set from `camera_main_entity` in `bevy_pbr::render::light::prepare_lights`),
but `views` is a render-world query. The lookup uses a main-world id against render-world entities, so it fails
(or could hit an unrelated entity) and the code falls back to `RenderShadowLodOrigin`.

The fallback (`get_shadow_lod_origin`) picks the window camera with the smallest entity id. With a second
camera far from the first one (e.g. a top-down orthographic map camera high above the scene), every mesh with a
`VisibilityRange` is out of range in all cascades of the main camera's shadow views.

**Repro (sketch)**

1. Spawn a perspective `Camera3d` (order 0) and, before it, a second window camera (order 1, viewport or
   minimap) placed 5 000 m above the scene.
2. Spawn a `DirectionalLight` with shadows and a cube with `VisibilityRange { end_margin: 900.0..1000.0, .. }`
   near the perspective camera.
3. The cube casts no shadow. Remove the `VisibilityRange`, or add `ShadowLodOrigin` to the perspective camera:
   the shadow appears.

Measured in our app: rendering with and without shadow maps differs on 0.06 % of the pixels; a test slab without
`VisibilityRange` casts a sharp shadow in the same frame.

**Suggested fix**

Resolve the camera by its main entity: e.g. build a `MainEntity -> render Entity` map of the camera views
before the loop (`ExtractedView::retained_view_entity.main_entity` of views with `ExtractedCamera`), or store
the camera's render entity on the shadow view.

**Workaround**

Add `ShadowLodOrigin` to the main camera.

**Status**

The fix above (a `MainEntity -> camera position` map built before the loop of `prepare_view_uniforms`) is applied
in our fork, with unit tests. Happy to open a PR.
