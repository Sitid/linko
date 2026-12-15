"""
generar_casos.py - Casos de prueba para comparar la versión Rust con la Python (que hace de referencia).

Arma una base de nombres ficticia (pruebas/base) y capturas sintéticas (pruebas/casos/*.pcapng) con scapy, y guarda
lo que responde el motor Python (captura_equipo.analizar_archivo) en un .json al lado de cada captura. La prueba
`cargo test --test diferencial` analiza las mismas capturas con Rust y exige el mismo resultado.

Uso (desde la carpeta del proyecto):  python rust/pruebas/generar_casos.py
Datos ficticios: IPs de ejemplo y nombres inventados. No usa la base real de muestras/.
"""

import json
import struct
import sys
from pathlib import Path

AQUI = Path(__file__).resolve().parent
PROYECTO = AQUI.parent.parent / "Viejo"  # la versión Python quedó guardada ahí (14/12)
sys.path.insert(0, str(PROYECTO))

import captura_equipo as ce  # noqa: E402
from openpyxl import Workbook  # noqa: E402
from scapy.layers.dhcp import BOOTP, DHCP  # noqa: E402
from scapy.layers.dns import DNS, DNSRR  # noqa: E402
from scapy.layers.inet import IP, UDP  # noqa: E402
from scapy.layers.l2 import ARP, Dot1Q, Ether  # noqa: E402
from scapy.utils import wrpcapng  # noqa: E402

BASE, CASOS = AQUI / "base", AQUI / "casos"
PROPIA = "02:00:00:00:00:99"
OUI = ce.cargar_oui()


def mac_de(palabra, final):
    prefijo = next(p for p, org in sorted(OUI.items()) if palabra in org.lower())
    h = prefijo.lower()[:6]
    return ":".join(h[i:i + 2] for i in (0, 2, 4)) + final


def crudo(mac):
    return bytes.fromhex(mac.replace(":", ""))


# ---------- base ficticia ----------

def armar_base():
    BASE.mkdir(parents=True, exist_ok=True)
    for viejo in BASE.iterdir():
        viejo.unlink()
    (BASE / "dns.csv").write_text(
        '"Zona","Nombre","IP"\n"x","pc01.dominio.local","10.0.0.5"\n"x","dcotrositio.dominio.local","192.168.1.20"\n'
        '"_msdcs","dc","10.0.0.9"\n"x","sw-prueba","10.0.0.50"\n"x","ForestDnsZones","10.0.0.8"\n'
        '"x","impresora-recepcion","10.0.0.30"\n"x","otro-nombre","10.0.0.60"\n', encoding="utf-8")
    (BASE / "relojes_prueba.csv").write_text("Nombre;IP;Origen\nReloj comedor;10.0.0.60;ficticio\n", encoding="utf-8-sig")
    (BASE / "aps_prueba.csv").write_text("Nombre,IP\nAP14,10.0.100.14\nAP-NUEVO,10.0.100.15\n", encoding="utf-8")
    # export de PowerShell 5 (UTF-16 con BOM), con el sistema operativo
    (BASE / "ad.csv").write_bytes("Name,DNSHostName,IPv4Address,OperatingSystem\n"
                                  "WKS-PRUEBA,wks-prueba.dominio.local,10.0.0.70,Windows 11 Pro\n"
                                  "SRV-ARCHIVOS,srv-archivos.dominio.local,10.0.0.80,Windows Server 2019\n".encode("utf-16"))
    # concesiones DHCP copiadas de la consola, con texto de la página arriba
    (BASE / "dhcp_consola.txt").write_text(
        "Concesiones de direcciones\nAyuda\nDirección IP del cliente\tNombre\tExpiración\tTipo\tId. único\n"
        "10.0.0.90\tnotebook-ventas.dominio.local\t1/1/2027\tDHCP\taa-bb-cc-00-00-90\n", encoding="utf-8")
    libro = Workbook()
    hoja = libro.active
    hoja.title = "NVR 1"
    hoja.append(["Listado de cámaras"])
    hoja.append([])
    hoja.append(["Nombre de la cámara", "IP de la cámara", "DVR", "Canal", "Fuente"])
    hoja.append(["Cámara portón", "192.168.20.205", "10.0.0.2", 3, "Captura"])
    hoja.append(["Sin nombre", "192.168.20.206", "10.0.0.2", 4, "Captura"])
    hoja.append(["Camera 01", "192.168.20.207", "10.0.0.3", 1.0, "Captura"])
    hoja.append(["Cámara Depósito", "192.168.20.208", "10.0.0.3", 2, None])
    otra = libro.create_sheet("Otra")
    otra.append(["Sin tabla"])
    libro.save(BASE / "camaras_prueba.xlsx")


# ---------- tramas ----------

def tlv(tipo, valor):
    return struct.pack("!H", (tipo << 9) | len(valor)) + valor


def lldp(mac, nombre, caps=0, ip=None, descripcion=None, med=None, puerto=b"\x05eth0"):
    cuerpo = tlv(1, b"\x04" + crudo(mac)) + tlv(2, puerto) + tlv(3, b"\x00\x78") + tlv(5, nombre.encode())
    if descripcion:
        cuerpo += tlv(6, descripcion.encode())
    if caps:
        cuerpo += tlv(7, struct.pack("!HH", caps, caps))
    if ip:
        cuerpo += tlv(8, b"\x05\x01" + bytes(map(int, ip.split("."))) + b"\x02\x00\x00\x00\x01\x00")
    for subtipo, valor in (med or []):
        cuerpo += tlv(127, b"\x00\x12\xbb" + bytes([subtipo]) + valor.encode())
    return Ether(src=mac, dst="01:80:c2:00:00:0e", type=0x88CC) / (cuerpo + tlv(0, b""))


def dot3(mac, destino, carga):
    return Ether(bytes.fromhex(destino.replace(":", "")) + crudo(mac) + struct.pack("!H", len(carga)) + carga)


def bpdu(mac):
    return dot3(mac, "01:80:c2:00:00:00", b"\x42\x42\x03" + b"\x00\x00\x02\x02\x3c" + b"\x00" * 33)


def cdp(mac, nombre, plataforma, ip, banderas):
    def t(tipo, valor):
        return struct.pack("!HH", tipo, len(valor) + 4) + valor
    direcciones = struct.pack("!I", 1) + b"\x01\x01\xcc" + struct.pack("!H", 4) + bytes(map(int, ip.split(".")))
    cuerpo = b"\x02\xb4\x00\x00" + t(1, nombre.encode()) + t(2, direcciones) + t(4, struct.pack("!I", banderas)) \
        + t(6, plataforma.encode())
    return dot3(mac, "01:00:0c:cc:cc:cc", b"\xaa\xaa\x03\x00\x00\x0c\x20\x00" + cuerpo)


def arp(mac, origen, destino=None, op=1):
    return Ether(src=mac, dst="ff:ff:ff:ff:ff:ff") / ARP(op=op, hwsrc=mac, psrc=origen, pdst=destino or origen)


def dhcp(mac, opciones, ciaddr="0.0.0.0"):
    return (Ether(src=mac, dst="ff:ff:ff:ff:ff:ff") / IP(src="0.0.0.0", dst="255.255.255.255") / UDP(sport=68, dport=67)
            / BOOTP(chaddr=crudo(mac), ciaddr=ciaddr) / DHCP(options=[("message-type", "request")] + opciones + ["end"]))


def udp(mac, origen, destino, puerto, carga, sport=None, mac_destino="ff:ff:ff:ff:ff:ff"):
    return (Ether(src=mac, dst=mac_destino) / IP(src=origen, dst=destino) / UDP(sport=sport or puerto, dport=puerto) / carga)


def nombre_nb(nombre, sufijo=0x00):
    crudo_nb = nombre.upper().ljust(15)[:15].encode() + bytes([sufijo])
    return b"\x20" + b"".join(bytes([0x41 + (b >> 4), 0x41 + (b & 0x0F)]) for b in crudo_nb) + b"\x00"


def nbns_registro(mac, nombre, ip):
    cab = struct.pack("!HHHHHH", 0x1234, 0x2910, 1, 0, 0, 1)
    pregunta = nombre_nb(nombre) + struct.pack("!HH", 0x20, 1)
    adicional = b"\xc0\x0c" + struct.pack("!HHIH", 0x20, 1, 300000, 6) + b"\x00\x00" + bytes(map(int, ip.split(".")))
    return udp(mac, ip, "10.0.0.255", 137, cab + pregunta + adicional)


def netbios_dgm(mac, nombre, ip):
    cab = bytes([0x11, 0x02]) + struct.pack("!H", 7) + bytes(map(int, ip.split("."))) + struct.pack("!HHH", 138, 200, 0)
    return udp(mac, ip, "10.0.0.255", 138, cab + nombre_nb(nombre) + nombre_nb("GRUPO", 0x1D) + b"\x00" * 20)


def sadp_respuesta(mac, ip, modelo, activado="true"):
    xml = (f'<?xml version="1.0" encoding="UTF-8"?><ProbeMatch><Uuid>X</Uuid><Types>inquiry</Types>'
           f'<DeviceDescription>{modelo}</DeviceDescription><DeviceSN>{modelo}20240101AAWR123456</DeviceSN>'
           f'<IPv4Address>{ip}</IPv4Address><IPv4Gateway>192.168.20.254</IPv4Gateway><DHCP>false</DHCP>'
           f'<SoftwareVersion>V5.7.3build 220112</SoftwareVersion><Activated>{activado}</Activated></ProbeMatch>')
    return udp(mac, ip, "239.255.255.250", 37020, xml.encode(), mac_destino="01:00:5e:7f:ff:fa")


def resp_mdns(mac, ip, nombre, txt):
    paquete = DNS(qr=1, aa=1, an=[DNSRR(rrname=f"{nombre}.local.", type="A", rdata=ip, ttl=120)],
                  ar=[DNSRR(rrname=f"{nombre}._ipp._tcp.local.", type="TXT", rdata=txt, ttl=120)])
    return udp(mac, ip, "224.0.0.251", 5353, bytes(paquete), mac_destino="01:00:5e:00:00:fb")


def ssdp(mac, ip):
    texto = (f"NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nLOCATION: http://{ip}:80/desc.xml\r\n"
             "SERVER: Brother/1.0 UPnP/1.0\r\nserver: repetido\r\nNT: upnp:rootdevice\r\n\r\n")
    return udp(mac, ip, "239.255.255.250", 1900, texto.encode(), mac_destino="01:00:5e:7f:ff:fa")


def onvif_hello(mac, ip):
    xml = ('<?xml version="1.0"?><s:Envelope><s:Body><d:Hello><d:Scopes>onvif://www.onvif.org/name/Camara%20Patio '
           'onvif://www.onvif.org/hardware/IPC-HFW1230S onvif://www.onvif.org/location/Patio%20Norte</d:Scopes>'
           f'<d:XAddrs>http://{ip}/onvif/device_service</d:XAddrs></d:Hello></s:Body></s:Envelope>')
    return udp(mac, ip, "239.255.255.250", 3702, xml.encode(), mac_destino="01:00:5e:7f:ff:fa")


def casos():
    hik, ubq, ruc = mac_de("hikvision", ":00:00:01"), mac_de("ubiquiti", ":00:00:02"), mac_de("ruckus", ":00:00:03")
    cid, rtk, hpe = mac_de("control id", ":00:00:04"), mac_de("realtek", ":00:00:05"), mac_de("hewlett packard enterprise", ":00:00:06")
    yea, bro, dah = mac_de("yealink", ":00:00:07"), mac_de("brother industries", ":00:00:08"), mac_de("dahua", ":00:00:09")
    cis, intel = mac_de("cisco", ":00:00:0a"), mac_de("intel corporate", ":00:00:0b")
    return {
        "camara_arranque": [arp(hik, "192.0.0.64", "192.0.0.128"), arp(hik, "192.0.0.64", "192.0.0.128"),
                            sadp_respuesta(hik, "192.168.20.205", "DS-2CD2043G2-I"), arp(hik, "192.168.20.205")],
        "camara_sin_nombre_dvr": [sadp_respuesta(hik, "192.168.20.206", "DS-2CD1123G0E-I")],
        "camara_arrancando": [arp(hik, "192.0.0.64", "192.0.0.128")],
        "camara_sin_sadp": [arp(hik, "192.168.20.208")],
        "nvr_sadp": [sadp_respuesta(hik, "10.0.0.2", "DS-7608NI-K2", activado="false")],
        "ip_de_fabrica": [arp(hik, "192.168.1.64")],
        "ubiquiti_respaldo": [dhcp(ubq, [("vendor_class_id", b"ubnt"), ("param_req_list", [1, 3, 6, 12, 15, 28, 42, 43])]),
                              dhcp(ubq, [("vendor_class_id", b"ubnt")]),
                              lldp(ubq, "U6-Mesh-Pro", caps=0x0c, ip="192.168.1.20", descripcion="U6-Mesh-Pro, 7.0.24")],
        "ap_ruckus_base": [lldp(ruc, "AP-VIEJO", caps=0x0c, ip="10.0.100.14", descripcion="Ruckus R510")],
        "ap_ruckus_sin_lldp": [dhcp(ruc, []), arp(ruc, "10.0.100.51")],
        "reloj_control_id": [dhcp(cid, [("hostname", b"ControlID-iDFace")]), arp(cid, "10.0.0.60", "10.0.0.254"),
                             arp(cid, "10.0.0.60", "10.0.0.254"), arp(cid, "10.0.0.60", "10.0.0.1")],
        "pc_windows": [dhcp(rtk, [("vendor_class_id", b"MSFT 5.0"), ("hostname", b"WKS-PRUEBA"),
                                  ("client_FQDN", b"\x00\x00\x00WKS-PRUEBA.dominio.local"),
                                  ("param_req_list", [1, 3, 6, 15, 31, 33, 43, 44, 46, 47, 119, 121, 249, 252])]),
                       nbns_registro(rtk, "WKS-PRUEBA", "10.0.0.70"), netbios_dgm(rtk, "WKS-PRUEBA", "10.0.0.70")],
        "pc_pide_ip_anterior": [dhcp(intel, [("requested_addr", "10.0.0.5"), ("hostname", b"pc01")])],
        "switch_lldp": [lldp(hpe, "SW-PRUEBA", caps=0x14, ip="10.0.0.50", descripcion="Aruba JL678A 6100 24G"),
                        bpdu(hpe)] + [arp(mac_de("realtek", f":01:00:{i:02x}"), f"10.0.1.{i}") for i in range(1, 7)],
        "switch_oculto": [arp(mac_de("realtek", f":02:00:{i:02x}"), f"10.0.2.{i}") for i in range(1, 7)],
        "dos_equipos": [arp(rtk, "10.0.0.71"), arp(intel, "10.0.0.72")],
        "telefono_lldp_med": [lldp(yea, "SIP-T33G", caps=0x24, ip="10.0.0.40",
                                   med=[(10, "SIP-T33G"), (6, "124.86.0.40"), (9, "Yealink")]),
                              dhcp(yea, [("hostname", b"SIP-T33G")])],
        "telefono_cdp": [cdp(cis, "SEP001122334455", "Cisco IP Phone 8841", "10.0.0.41", 0x90)],
        "impresora_mdns_ssdp": [resp_mdns(bro, "10.0.0.30", "BRN001122334455", [b"ty=Brother HL-L2350DW", b"rp=ipp/print"]),
                                ssdp(bro, "10.0.0.30")],
        "onvif_dahua": [onvif_hello(dah, "10.0.0.45")],
        "vlan_mac_local_169": [Ether(src="06:11:22:33:44:55", dst="ff:ff:ff:ff:ff:ff") / Dot1Q(vlan=45)
                               / ARP(op=1, hwsrc="06:11:22:33:44:55", psrc="169.254.10.10", pdst="169.254.10.10"),
                               Ether(src="06:11:22:33:44:55", dst="ff:ff:ff:ff:ff:ff") / Dot1Q(vlan=45)
                               / IP(src="169.254.10.10", dst="255.255.255.255") / UDP(sport=5000, dport=5001) / b"x"],
        "ip_incoherente": [arp(yea, "192.168.20.205")],
        "malformadas": [Ether(src=rtk, dst="ff:ff:ff:ff:ff:ff", type=0x0806) / b"\x00\x01\x08",
                        Ether(src=rtk, dst="ff:ff:ff:ff:ff:ff", type=0x0800) / b"\x45\x00\x00",
                        arp(rtk, "10.0.0.73")],
        "dos_ips_mismo_equipo": [arp(intel, "10.0.0.74"), arp(intel, "10.0.0.75"), arp(intel, "10.0.0.74")],
        "dhcp_mac_en_base": [dhcp("aa:bb:cc:00:00:90", [("hostname", b"notebook-x")]), arp("aa:bb:cc:00:00:90", "10.0.0.91")],
        "nada": [],
    }


def main():
    armar_base()
    base = ce.Base(BASE)
    volcado = {"por_mac": base.por_mac, "por_ip": base.por_ip, "todos": [[ip, e] for ip, e in base.todos.items()],
               "grabadores": [[ip, n] for ip, n in base.grabadores.items()]}
    (AQUI / "base_esperada.json").write_text(json.dumps(volcado, ensure_ascii=False, indent=1), encoding="utf-8")
    CASOS.mkdir(exist_ok=True)
    for viejo in CASOS.iterdir():
        viejo.unlink()
    for nombre, tramas in casos().items():
        ruta = CASOS / f"{nombre}_notebook-{PROPIA.replace(':', '')}.pcapng"
        for i, t in enumerate(tramas):
            t.time = 1_765_000_000 + i * 2.5 + 0.25
        if tramas:
            wrpcapng(str(ruta), tramas)
        else:
            wrpcapng(str(ruta), [Ether(src=PROPIA, dst="ff:ff:ff:ff:ff:ff") / ARP(psrc="0.0.0.0", pdst="10.0.0.1")])
        r = ce.analizar_archivo(ruta, base)
        ruta.with_suffix(".json").write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
        print(f"{nombre:24} {r['linea'] or '(nada)'}")


if __name__ == "__main__":
    main()
