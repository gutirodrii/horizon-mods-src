"""Escribe todo data/ y assets/ del mod, y el icono.

    python tools/generar.py

Para añadir un material basta una línea en MATERIALES. Quitar uno borra sus bloques de los mundos.
"""
import json
import shutil
from pathlib import Path

from PIL import Image, ImageDraw

RAIZ = Path(__file__).resolve().parent.parent
ID = "compact_blocks"
PICO, PALA = "pickaxe", "shovel"

# bloque: (plantilla, herramienta, dureza, resistencia, inglés, español, adjetivo español)
# La plantilla es el propio bloque salvo si cae, no es un cubo entero o tiene orientación.
MATERIALES = {
    "cobblestone": (None, PICO, 2.0, 6.0, "Cobblestone", "Roca", "compacta"),
    "cobbled_deepslate": (None, PICO, 3.5, 6.0, "Cobbled Deepslate", "Pizarra profunda rocosa", "compacta"),
    "stone": (None, PICO, 1.5, 6.0, "Stone", "Piedra", "compacta"),
    "andesite": (None, PICO, 1.5, 6.0, "Andesite", "Andesita", "compacta"),
    "diorite": (None, PICO, 1.5, 6.0, "Diorite", "Diorita", "compacta"),
    "granite": (None, PICO, 1.5, 6.0, "Granite", "Granito", "compacto"),
    "tuff": (None, PICO, 1.5, 6.0, "Tuff", "Toba", "compacta"),
    "calcite": (None, PICO, 0.75, 0.75, "Calcite", "Calcita", "compacta"),
    "blackstone": (None, PICO, 1.5, 6.0, "Blackstone", "Piedra negra", "compacta"),
    "basalt": ("smooth_basalt", PICO, 1.25, 4.2, "Basalt", "Basalto", "compacto"),
    "netherrack": (None, PICO, 0.4, 0.4, "Netherrack", "Netherrack", "compacto"),
    "end_stone": (None, PICO, 3.0, 9.0, "End Stone", "Piedra del End", "compacta"),
    "soul_sand": ("clay", PALA, 0.5, 0.5, "Soul Sand", "Arena de almas", "compacta"),
    "dirt": (None, PALA, 0.5, 0.5, "Dirt", "Tierra", "compacta"),
    "sand": ("clay", PALA, 0.5, 0.5, "Sand", "Arena", "compacta"),
    "red_sand": ("clay", PALA, 0.5, 0.5, "Red Sand", "Arena roja", "compacta"),
    "gravel": ("clay", PALA, 0.6, 0.6, "Gravel", "Grava", "compacta"),
}
# prefijo del id, cuántos bloques guarda, cuánto más duro es, prefijo inglés, marco (claro, medio, oscuro)
NIVELES = [
    ("compact", 9, 1.5, "Compact", ((216, 216, 216), (150, 150, 150), (70, 70, 70))),
    ("double_compact", 81, 2.0, "Double Compact", ((255, 224, 110), (222, 160, 40), (112, 70, 14))),
    ("triple_compact", 729, 3.0, "Triple Compact", ((160, 250, 236), (62, 198, 190), (16, 88, 96))),
]


def escribir(ruta, datos):
    destino = RAIZ / ruta
    destino.parent.mkdir(parents=True, exist_ok=True)
    destino.write_text(json.dumps(datos, indent=2, ensure_ascii=False) + "\n", encoding="utf8", newline="\n")


def marco(nivel, colores):
    """Marco de metal de 16x16: esquinas, luego borde completo, luego borde y remaches al centro."""
    claro, medio, oscuro = colores
    img = Image.new("RGBA", (16, 16))
    px = img.putpixel
    largo = 5 if nivel == 0 else 16
    for i in range(16):
        if min(i, 15 - i) < largo:
            for x, y, c in ((i, 0, claro), (0, i, claro), (i, 15, oscuro), (15, i, oscuro)):
                px((x, y), (*c, 255))
            if nivel == 0 or nivel == 2:  # segunda línea del borde
                if 0 < i < 15:
                    for x, y in ((i, 1), (1, i), (i, 14), (14, i)):
                        px((x, y), (*medio, 255))
    if nivel == 1:
        for x in (1, 2, 13, 14):
            for y in (1, 2, 13, 14):
                px((x, y), (*medio, 255))
    if nivel == 2:
        for cx, cy in ((7, 2), (7, 12), (2, 7), (12, 7)):
            for dx in (0, 1):
                for dy in (0, 1):
                    px((cx + dx, cy + dy), (*(claro if dx + dy == 0 else medio), 255))
    return img


def icono():
    img = Image.new("RGBA", (128, 128))
    d = ImageDraw.Draw(img)
    d.rectangle((8, 8, 119, 119), fill=(104, 104, 108, 255))
    for i in range(3):
        for j in range(3):
            x, y = 20 + i * 30, 20 + j * 30
            d.rectangle((x, y, x + 26, y + 26), fill=(146, 146, 150, 255))
            d.rectangle((x, y, x + 26, y + 4), fill=(178, 178, 182, 255))
            d.rectangle((x, y + 22, x + 26, y + 26), fill=(118, 118, 122, 255))
    img.alpha_composite(marco(1, NIVELES[1][4]).resize((128, 128), Image.NEAREST))
    img.save(RAIZ / "icon.png")


def modelo(material, nivel):
    lados = ("down", "up", "north", "south", "west", "east")
    textura = f"minecraft:block/{material}"
    tapa, lado = (f"{textura}_top", f"{textura}_side") if material == "basalt" else (textura, textura)

    def cubo(nombre):
        return {"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
            c: {"uv": [0, 0, 16, 16], "texture": nombre(c), "cullface": c} for c in lados}}

    return {
        "parent": "minecraft:block/block",
        "textures": {"particle": lado, "end": tapa, "side": lado, "frame": f"{ID}:block/frame_{nivel + 1}"},
        "elements": [cubo(lambda c: "#end" if c in ("down", "up") else "#side"), cubo(lambda c: "#frame")],
    }


def main():
    for carpeta in ("data", "assets"):
        shutil.rmtree(RAIZ / carpeta, ignore_errors=True)
    en, es, etiquetas, pestana = {}, {}, {PICO: [], PALA: []}, []
    for n, nivel in enumerate(NIVELES):
        ruta = RAIZ / f"assets/{ID}/textures/block/frame_{n + 1}.png"
        ruta.parent.mkdir(parents=True, exist_ok=True)
        marco(n, nivel[4]).save(ruta)
    for material, (plantilla, herramienta, dureza, resistencia, ingles, espanol, adjetivo) in MATERIALES.items():
        anterior, recetas = f"minecraft:{material}", []
        for n, (prefijo, cantidad, factor, prefijo_en, _) in enumerate(NIVELES):
            nombre = f"{prefijo}_{material}"
            bloque = f"{ID}:{nombre}"
            escribir(f"data/{ID}/horizon/block/{nombre}.json", {
                "template": f"minecraft:{plantilla or material}",
                "properties": {"hardness": round(dureza * factor, 3),
                               "explosion_resistance": round(resistencia * factor, 3),
                               "sounds": f"minecraft:{material}"}})
            escribir(f"data/{ID}/loot_table/blocks/{nombre}.json", {
                "type": "minecraft:block",
                "pools": [{"condition": {"type": "minecraft:survives_explosion"},
                           "entries": [{"type": "minecraft:item", "name": bloque}], "rolls": 1}]})
            escribir(f"data/{ID}/recipe/{nombre}.json", {
                "type": "minecraft:crafting_shaped", "category": "building",
                "key": {"#": anterior}, "pattern": ["###"] * 3, "result": {"id": bloque}})
            escribir(f"data/{ID}/recipe/{nombre}_unpack.json", {
                "type": "minecraft:crafting_shapeless", "category": "building",
                "ingredients": [bloque], "result": {"count": 9, "id": anterior}})
            recetas += [bloque, f"{bloque}_unpack"]
            escribir(f"assets/{ID}/blockstates/{nombre}.json", {"variants": {"": {"model": f"{ID}:block/{nombre}"}}})
            escribir(f"assets/{ID}/models/block/{nombre}.json", modelo(material, n))
            escribir(f"assets/{ID}/items/{nombre}.json",
                     {"model": {"type": "minecraft:model", "model": f"{ID}:block/{nombre}"}})
            en[f"block.{ID}.{nombre}"] = f"{prefijo_en} {ingles} (×{cantidad})"
            es[f"block.{ID}.{nombre}"] = f"{espanol} {adjetivo} ×{cantidad}"
            etiquetas[herramienta].append(bloque)
            pestana.append(bloque)
            anterior = bloque
        # El libro de recetas las muestra todas al conseguir el primer bloque del material.
        escribir(f"data/{ID}/advancement/recipes/{material}.json", {
            "parent": "minecraft:recipes/root",
            "criteria": {"has_block": {"trigger": "minecraft:inventory_changed",
                                       "conditions": {"items": [{"items": f"minecraft:{material}"}]}}},
            "requirements": [["has_block"]],
            "rewards": {"recipes": recetas}})
    for herramienta, bloques in etiquetas.items():
        escribir(f"data/minecraft/tags/block/mineable/{herramienta}.json", {"values": bloques})
    escribir(f"data/{ID}/horizon/creative_tab/compact_blocks.json", {
        "title": f"itemGroup.{ID}.compact_blocks", "icon": f"{ID}:double_compact_cobblestone", "items": pestana})
    en[f"itemGroup.{ID}.compact_blocks"] = "Compact Blocks"
    es[f"itemGroup.{ID}.compact_blocks"] = "Bloques compactos"
    escribir(f"assets/{ID}/lang/en_us.json", en)
    escribir(f"assets/{ID}/lang/es_es.json", es)
    # El empaquetador deja fuera el LICENSE de la raíz en los mods sin código.
    shutil.copy(RAIZ / "LICENSE", RAIZ / f"assets/{ID}/license.txt")
    icono()
    print(f"{len(pestana)} bloques de {len(MATERIALES)} materiales")


if __name__ == "__main__":
    main()
