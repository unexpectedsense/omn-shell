# Laboratorio de materiales: vidrio y metal líquido con Rune

Documento de consulta de la investigación (Fase 1) y de las superficies de prueba
(Fase 2) realizadas en la rama local `experimental`.

- Fecha: 2026-12-24
- Rama: `experimental` (creada desde `development`, sin merge ni push)
- Checkout de Rune usado: `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/efdfd97`
- Rev de Rune: `efdfd97e11b2c22120014f495cb4ef3c198f9719`
- Compositor de prueba: **niri 26.04 (Nixpkgs), Wayland**

El checkout contiene `examples/`, `crates/rune-fx` y `crates/rune-light`. No se
clonó el repositorio de Rune dentro del proyecto ni se cambió su versión.

---

## 1. Investigación: cómo se construyen las superficies

### 1.1 Vidrio

En Rune conviven varias técnicas distintas de vidrio:

| Técnica | API principal | Qué desenfoca | Dónde funciona |
| --- | --- | --- | --- |
| Blur dentro de la ventana | `El::backdrop_blur(sigma)` + `.fill(tinte)` | Contenido ya dibujado detrás del elemento **en la misma ventana** | Todas las plataformas; también headless |
| Material del sistema por elemento | `El::system_material(SystemMaterial::Glass)` | Lo que hay detrás de la ventana bajo la región redondeada del elemento | macOS, Windows 11 opt-in y Wayland con `ext_background_effect_v1`/KDE blur |
| Backdrop de toda la ventana | `WindowBackdrop::Blur` / `Mica` / `Acrylic` | Toda la superficie de la ventana o overlay | Wayland (`Blur`) y Windows 11 (materiales Mica/Acrylic) |
| Vidrio grueso refractivo | `rune-light` (`Glass`, `GlassRenderer`, `GlassSettings`, `GlassLight`) | Frame renderizado que se usa como backdrop del slab de vidrio | GPU; necesita `Compositor<S>` o render propio |

#### `El::backdrop_blur`

- Desenfoca el contenido que Rune ya dibujó detrás del elemento dentro de la
  misma ventana.
- Respeta las esquinas redondeadas, clips y el backdrop root de capas aisladas.
- `sigma` es la desviación estándar gaussiana en puntos; por encima de ~78 pt a
  2x deja de crecer.
- **No sirve para ver el escritorio a través del dock**: no lee lo que hay fuera
  de la ventana.
- Ejemplo de referencia: `examples/frosted-bar`.

#### `El::system_material`

- Pide blur detrás de la ventana para el rectángulo y radio del elemento.
- En Wayland se activa en ventanas GPU transparentes u overlays cuando el
  compositor anuncia `ext_background_effect_v1` (`Capability::Blur`) o
  `org_kde_kwin_blur_manager`.
- Reglas de `fill` en Wayland/Windows:
  - Sin `fill`: el material se dibuja solo (en Wayland queda transparente sobre
    el blur).
  - `fill` translúcido (`alpha < 1`): el `fill` es el tinte sobre el blur vivo.
  - `fill` opaco (`alpha >= 1`): gana el `fill` y no se pide material/blur.
- En macOS usa `NSGlassEffectView` / `NSVisualEffectView`.
- En Windows 11 usa Acrylic con la feature opt-in
  `windows-system-material`.
- En Wayland no hay parámetro de opacidad del blur: el efecto es todo-o-nada y
  se desactiva cuando la opacidad efectiva baja de `0.10`.
- Respeta `App::max_native_materials` (por defecto 4 por ventana).
- Si el compositor no lo soporta, cae al `fill` o a un tinte neutro.
- `RUNE_SYSTEM_MATERIAL=off` fuerza el fallback a tinte plano.
- Ejemplos de referencia: `examples/glass-card`, `examples/glass-panel`, y el
  uso real en `omn-settings-app` / `omn-bar`.

#### `WindowBackdrop`

- `None` es el valor por defecto y no hace peticiones de backdrop.
- `Mica`, `MicaAlt` y `Acrylic` son materiales de Windows 11.
- `Blur` es el blur de toda la superficie en Wayland
  (`ext_background_effect_v1`, con fallback KDE).
- En Wayland `WindowBackdrop::Blur` tiene precedencia sobre
  `El::system_material` y desenfoca toda la superficie, incluidos márgenes
  transparentes y sombras.
- `Cx::window_backdrop_supported(WindowBackdrop::Blur)` permite consultar si el
  compositor puede activar el blur.
- Para tarjetas redondeadas suele ser mejor `system_material` por elemento;
  `WindowBackdrop::Blur` puede desenfocar el margen transparente donde vive la
  sombra.

#### `rune-light` y `Compositor<S>`

- `rune_light::Glass` describe un slab de vidrio:
  - `thickness`, `bevel`, `dome`, `gap`
  - `ior`, `dispersion`, `frost`, `presence`
  - `tint` (absorción Beer–Lambert por px), `rim_glow`
- `GlassRenderer` lee un backdrop renderizado y una textura de fluencia/GI, y
  escribe el frame completo con refracción Snell, Fresnel, absorción,
  dispersión de 8 longitudes de onda y frost mediante una pirámide de blur.
- `GlassSettings` expone `env`, `shadow`, `shadow_offset`, `shadow_blur` y
  `caustic`.
- `LightRenderer` aporta luces, sombras suaves, AO, rim, god rays y GI sobre
  primitivas `Prim` (rects redondeados analíticos).
- `examples/site-scenes` renderiza la base con `Renderer` en `Rgba16Float`,
  aplica `GlassRenderer` y resuelve a 8 bits; la escena `light` usa
  `LightRenderer`.
- `examples/lab` conecta `rune-fx` y `rune-light` dentro de un
  `Compositor<Lab>`: reparte las instancias de Rune entre listas de UI, texto,
  primitivas y capas de efecto, usa `FxRenderer` y `LightRenderer`, y resuelve
  el frame HDR al target final.

### 1.2 Metal líquido

La imagen `demo/fx/liquid-metal.png` la produce la galería de `rune-fx` con:

```rust
Fx::fill(LiquidMetalParams::chrome())
```

El efecto es el fill `LiquidMetal` de `crates/rune-fx/src/fill/styles.rs` y el
shader `crates/rune-fx/src/shaders/fill.wgsl`.

Parámetros de `LiquidMetalParams`:

| Parámetro | Significado |
| --- | --- |
| `tint` | Reflectancia a incidencia normal (color del metal) |
| `light` | Color de las luces del estudio |
| `flow` | Amplitud del oleaje (`0` = metal quieto) |
| `scale` | Tamaño de las ondas en pt |
| `speed` | Velocidad del flujo |
| `bevel` | Ancho del borde enrollado en pt |
| `dome` | Curvatura de la cara |
| `angle` | Inclinación del estudio en radianes |
| `iridescence` | Película fina donde más se curva |
| `contrast` | Contraste del estudio |
| `anchor` | `FillAnchor::World` o `FillAnchor::Element` |

Parámetros comunes del fill:

- `.border(width)`: dibuja un tubo/borde metálico en lugar de relleno completo.
- `.intensity(k)`: intensidad del fill.

Presets: `chrome`, `gold`, `rose`, `gunmetal`.

El efecto es determinista para `(tiempo, seed)` y solo se anima cuando
`flow > 0` y `speed > 0`. `examples/site-scenes` usa una variante concreta:

```rust
LiquidMetalParams {
    tint: rgb(0xe4e9f0),
    light: rgb(0xd8e6ff),
    flow: 0.12,
    scale: 180.0,
    speed: 0.2,
    bevel: 18.0,
    dome: 0.85,
    angle: -0.5,
    iridescence: 0.0,
    contrast: 1.2,
    ..LiquidMetalParams::chrome()
}
.anchor(FillAnchor::Element)
```

### 1.3 Linux/Wayland: prueba en niri

Compositor probado: **niri 26.04 (Nixpkgs)** sobre Wayland.

niri anuncia `ext_background_effect_v1` (`set_blur_region`) y también soporta
`org_kde_kwin_blur_manager`. En la prueba:

- `cx.window_backdrop_supported(WindowBackdrop::Blur)` devolvió `true`.
- La variante `compositor` mostró blur real del contenido detrás de la tarjeta,
  no un tinte plano.
- Se verificó con una captura `grim` comparando antes y después de colocar una
  ventana de bandas de color de fondo: el interior de la tarjeta cambió de forma
  suave y desenfocada, mientras fuera de la tarjeta las bandas seguían nítidas.

Consideraciones de niri:

- niri puede activar `xray` (blur del wallpaper en lugar de las ventanas de
  debajo) y `noise` (grano) según sus reglas `window-rule`/`layer-rule`.
- Las reglas actuales de `omn-bar`, `omn-dock` y `omn-settings-app` ya usan
  `xray false` y `noise 0.0`.
- Si se quiere un acabado limpio para el laboratorio, se puede añadir una regla
  `window-rule` para `omn-material-lab` similar a la de `omn-settings-app`; no se
  aplicó automáticamente ninguna regla nueva.

### 1.4 Dónde se toman los colores

El laboratorio usa exclusivamente colores derivados del tema:

- `rune::tok::theme(dark)` para fondos, tarjetas, textos, separadores y knobs.
- `rune::tok::accent(0, dark)` para el acento.
- `Color` / `oklcha` para mezclas y alfas.

No hay colores hex fijos en el ejemplo:

- Tinte de vidrio: `theme.card.alpha(alpha)`.
- Textos y bordes: `theme.text`, `theme.separator`, `theme.card_border`.
- Patrón de fondo: `theme.bg`, `theme.card`, `theme.knob`, `theme.text`,
  `theme.separator` y `accent`.
- Metal líquido: `tint` derivado de `theme.knob`/`theme.card`, `light` de
  `theme.knob`/`accent`.
- `rune-light`: absorción derivada de `theme.card`, lámpara de
  `theme.knob`/`accent`.

---

## 2. Superficies de prueba (rama `experimental`)

Commits:

- `5bc2bc1` — `feat(lab): add compositor blur glass test surface`
- `37c4010` — `feat(lab): add simulated in-window blurred glass`
- `0d793f4` — `feat(lab): add liquid metal test surface`
- `54c832d` — `feat(lab): add glass with liquid metal border`
- `125d6c3` — `feat(lab): add rune-light refractive glass surface`

Archivos relevantes:

- `crates/omn-dock/examples/material_lab.rs` — laboratorio completo.
- `crates/omn-dock/Cargo.toml` y `Cargo.lock` — dev-dependencies `rune-fx` y
  `rune-light` desde el mismo rev de Rune.
- `crates/omn-dock/snapshots/material/` — capturas PNG de cada variante.

El binario `omn-dock` no cambió; todo vive en un ejemplo aparte.

### Tabla de variantes

| Escena | Tecla | API principal | Qué es real / aproximación |
| --- | --- | --- | --- |
| `compositor` | `1` | `El::system_material(SystemMaterial::Glass)` en ventana transparente | **Real** en niri: blur del compositor detrás de la tarjeta. En snapshot headless solo se ve el tinte plano. |
| `simulated` | `2` | `El::backdrop_blur(sigma)` + `fill(theme.card.alpha(alpha))` | **Aproximación**: desenfoca el patrón dibujado dentro de la ventana; no ve el escritorio. |
| `metal` | `3` | `El::effect` + `Compositor` + `rune_fx::Fx::fill(LiquidMetalParams)` | **Real**: render GPU de metal líquido animado. |
| `combined` | `4` | `El::backdrop_blur` + borde `rune_fx::Fx::fill(...).border(width)` | **Real** como composición GPU local; el vidrio sigue siendo una aproximación in-window. |
| `light-glass` | `5` | `Compositor` + `rune_light::{Glass, GlassRenderer, GlassSettings, GlassLight}` | **Real** como vidrio grueso refractivo sobre el frame interno; no ve el escritorio. |

### Snapshots generados

Ubicación: `crates/omn-dock/snapshots/material/`

- `compositor.png`
- `simulated.png`
- `liquid-metal.png`
- `combined.png`
- `light-glass.png`

Todos son captures Rune de 1440×840 (`--scale 2`, `--size 720x420`) en tema
oscuro. Fueron revisados visualmente.

El snapshot `compositor.png` muestra honestamente el límite headless: al no
existir un compositor detrás, `system_material` cae a su tinte plano sobre el
patrón de la ventana. El blur real se comprueba en vivo en niri.

---

## 3. Cómo observar las pruebas

### Requisitos

- Estar en la rama `experimental`.
- Tener el entorno de desarrollo de Nix del repositorio.
- El compositor con blur es niri; las demás variantes funcionan en cualquier
  Wayland/GPU compatible.

### Ejecutar en pantalla

Desde la raíz del repositorio:

```sh
nix develop
```

Abrir una variante:

```sh
cargo run -p omn-dock --example material_lab -- --scene compositor
cargo run -p omn-dock --example material_lab -- --scene simulated
cargo run -p omn-dock --example material_lab -- --scene metal
cargo run -p omn-dock --example material_lab -- --scene combined
cargo run -p omn-dock --example material_lab -- --scene light-glass
```

También se puede lanzar sin entrar a la shell:

```sh
nix develop -c cargo run -p omn-dock --example material_lab -- --scene compositor
```

La ventana se abre flotante, sin bordes, con tamaño 720×420 pt. La variante
`compositor` deja el fondo transparente para que se vea el escritorio a través
del cristal; el resto dibuja un patrón temático dentro de la ventana.

### Alternar variantes en vivo

Con la ventana del laboratorio enfocada:

- `1` — Compositor glass
- `2` — Simulated glass
- `3` — Liquid metal
- `4` — Glass + metal border
- `5` — rune-light glass
- `t` — alternar tema oscuro/claro
- `Esc` — salir

### Parámetros ajustables

Se pueden pasar por línea de comandos antes o después de `--scene`:

```sh
cargo run -p omn-dock --example material_lab -- \
  --scene combined \
  --radius 32 \
  --alpha 0.45 \
  --blur 24 \
  --border 10 \
  --flow 0.8 \
  --metal-scale 180 \
  --speed 0.5 \
  --bevel 20 \
  --dome 0.7 \
  --angle -0.25 \
  --iridescence 0.15 \
  --contrast 1.2
```

Referencia de parámetros:

- `--radius`: radio de la tarjeta.
- `--alpha`: alfa del tinte de vidrio (0..1).
- `--blur`: sigma del blur in-window en pt.
- `--frost`: frost 0..1 de `light-glass`.
- `--border`: ancho del borde metálico de `combined`.
- `--flow`, `--metal-scale`, `--speed`, `--bevel`, `--dome`, `--angle`,
  `--iridescence`, `--contrast`: parámetros de `LiquidMetalParams`.

### Regenerar snapshots

```sh
nix develop -c cargo run -p omn-dock --example material_lab -- \
  --scene compositor --theme dark --scale 2 --size 720x420 \
  --snap crates/omn-dock/snapshots/material/compositor.png --at 1.0
```

Cambiando `--scene` y el nombre del PNG se regeneran las demás variantes.

### Verificación automática

El ejemplo no altera los tests ni los snapshots del dock. Se puede comprobar:

```sh
nix develop -c cargo test --workspace
nix develop -c scripts/verify-dock-snapshots.sh
```

Resultados observados:

- `cargo test --workspace`: todo pasa.
- `scripts/verify-dock-snapshots.sh`: `dock snapshots: all identical`.
- Las cinco variantes se lanzaron en vivo en niri sin fallos.

---

## 4. Conclusiones y limitaciones para el dock real

1. **Para ver el escritorio detrás del dock, el único camino real es el blur
   del compositor**: `El::system_material` por elemento o
   `WindowBackdrop::Blur` en Wayland. `El::backdrop_blur` no puede hacerlo.
2. **`El::backdrop_blur` es útil para superficies internas**: paneles, tarjetas
   o barras con contenido propio detrás, y para aproximaciones que funcionan en
   todos los sistemas y en headless.
3. **`rune-fx` funciona bien para metal líquido y bordes metálicos** mediante
   slots `El::effect` y un `Compositor`. Es opaco y no depende del compositor,
   pero animar requiere repintar cada frame (`Compositor::animating`).
4. **`rune-light` da el vidrio más realista** (refracción, Fresnel, dispersión,
   frost), pero exige render offscreen, resolver HDR y es bastante más caro en
   GPU; para el dock habría que medirlo con `--profile perf` y valorar si
   compensa.
5. **El blur del compositor depende del entorno**: Wayland + protocolo
   (`ext_background_effect_v1`/KDE) + reglas de niri (`xray`, `noise`, `blur`).
   En niri funciona, pero conviene revisar las reglas si se ve blur del
   wallpaper en vez de las ventanas de debajo o grano sobre el cristal.
6. **`rune-fx`/`rune-light` requieren GPU con capacidades adicionales**
   (`VERTEX_STORAGE`/`FRAGMENT_STORAGE` para `rune-fx`) y añaden dependencias y
   coste de compilación/arranque; en este laboratorio se añadieron solo como
   dev-dependencies del ejemplo, desde el mismo checkout de Rune.
