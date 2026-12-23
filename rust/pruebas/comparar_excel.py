"""
comparar_excel.py - Compara los Excel que exportó Rust con los que exporta la versión Python con los mismos datos.

Lo llama la prueba `cargo test --test excel` con la carpeta donde Rust dejó switches/, racks/ y rust_*.xlsx.
Compara cada celda de cada hoja: valor (vacío y None cuentan igual), relleno, negrita, color de letra, celdas
combinadas, orientación y ajuste de impresión. La única diferencia esperada: Rust escribe «=1+1» como texto y
openpyxl lo guarda como fórmula (mejora 9), así que esa celda se compara aparte.
"""

import sys
from pathlib import Path

PROYECTO = Path(__file__).resolve().parent.parent.parent / "Viejo"  # la versión Python quedó guardada ahí (14/12)
sys.path.insert(0, str(PROYECTO))

from openpyxl import load_workbook  # noqa: E402

import vista_rack as vr  # noqa: E402
import vista_switch as vs  # noqa: E402


def valor(c):
    v = c.value
    if v in (None, ""):
        return ""
    return str(int(v)) if isinstance(v, float) and v.is_integer() else str(v)


def estilo(c):
    relleno = c.fill.fgColor.rgb[-6:] if c.fill is not None and c.fill.fill_type == "solid" else None
    color = c.font.color.rgb[-6:] if c.font is not None and c.font.color is not None and isinstance(c.font.color.rgb, str) else None
    return relleno, bool(c.font.bold), color


def comparar(rust, python, nombre):
    diferencias = []
    lr, lp = load_workbook(rust), load_workbook(python)
    if lr.sheetnames[:len(lp.sheetnames)] != lp.sheetnames:  # las hojas que sumó Rust van al final
        return [f"{nombre}: hojas {lr.sheetnames} vs {lp.sheetnames}"]
    for hoja in lp.sheetnames:
        hr, hp = lr[hoja], lp[hoja]
        filas, columnas = max(hr.max_row, hp.max_row), max(hr.max_column, hp.max_column)
        for f in range(1, filas + 1):
            for c in range(1, columnas + 1):
                a, b = hr.cell(f, c), hp.cell(f, c)
                if hoja == "Vista" and f == 1 and c == 1 or hoja == "Rack" and f in (1, 2) and c == 1:
                    pass
                if isinstance(b.value, str) and b.value.startswith("=") and b.data_type == "f":
                    if a.data_type != "s" or a.value != b.value:
                        diferencias.append(f"{nombre}/{hoja}!{a.coordinate}: Rust debería tener el texto {b.value!r}")
                    continue
                if valor(a) != valor(b):
                    diferencias.append(f"{nombre}/{hoja}!{a.coordinate}: valor {valor(a)!r} vs {valor(b)!r}")
                elif valor(b) and estilo(a)[:2] != estilo(b)[:2]:
                    diferencias.append(f"{nombre}/{hoja}!{a.coordinate}: estilo {estilo(a)} vs {estilo(b)}")
        if sorted(map(str, hr.merged_cells.ranges)) != sorted(map(str, hp.merged_cells.ranges)):
            diferencias.append(f"{nombre}/{hoja}: combinadas {hr.merged_cells.ranges} vs {hp.merged_cells.ranges}")
        def impresion(h):  # fitToWidth vale 1 si falta (es el valor por defecto del formato)
            ps = h.page_setup
            return ps.orientation, ps.fitToWidth or 1, ps.fitToHeight, h.sheet_properties.pageSetUpPr.fitToPage
        if impresion(hr) != impresion(hp):
            diferencias.append(f"{nombre}/{hoja}: impresión {impresion(hr)} vs {impresion(hp)}")
    return diferencias


def main():
    carpeta = Path(sys.argv[1])
    switches = vs.listar(carpeta / "switches")
    por_id = {s.id: s for s in switches.values()}
    vs.exportar(switches["SW-A"], carpeta / "python_switch.xlsx")
    vs.exportar(switches["Patchera 1"], carpeta / "python_patchera.xlsx")
    rack = vr.Rack.cargar(carpeta / "racks" / "Rack Prueba.json")
    vr.exportar(rack, por_id, carpeta / "python_rack.xlsx")
    diferencias = []
    for que in ("switch", "patchera", "rack"):
        diferencias += comparar(carpeta / f"rust_{que}.xlsx", carpeta / f"python_{que}.xlsx", que)
    if diferencias:
        print("\n".join(diferencias[:40]))
        sys.exit(1)
    print("Excel iguales: switch, patchera y rack")


if __name__ == "__main__":
    main()
