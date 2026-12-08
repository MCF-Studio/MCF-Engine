"""Exécute un script du dépôt dans le Blender ouvert (extension Blender MCP locale)."""
import argparse
import json
import socket
from pathlib import Path


def appeler(type_commande, params):
    with socket.create_connection(("127.0.0.1", 9876), timeout=10) as connexion:
        connexion.settimeout(600)
        connexion.sendall(json.dumps({"type": type_commande, "params": params}).encode())
        donnees = bytearray()
        while True:
            morceau = connexion.recv(65536)
            if not morceau:
                raise RuntimeError("Blender a fermé la connexion avant la réponse")
            donnees.extend(morceau)
            try:
                reponse = json.loads(donnees)
                break
            except (json.JSONDecodeError, UnicodeDecodeError):
                continue
    if reponse.get("status") != "success":
        raise RuntimeError(json.dumps(reponse, ensure_ascii=False))
    return reponse["result"]


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("script", type=Path)
    args = ap.parse_args()
    chemin = args.script.resolve()
    code = f"__file__ = {str(chemin)!r}\n" + chemin.read_text(encoding="utf-8")
    print(json.dumps(appeler("execute_code", {"code": code}), ensure_ascii=False))
