
from pathlib import Path
import sys
ROOT = Path(__file__).resolve().parent.parent

# Ajouter la racine du projet au chemin de recherche Python.
sys.path.insert(0, str(ROOT))


from client_python.crypto import encrypt

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "tests" / "crypto_reference_vectors.txt"

PACKET_TYPES = range(1, 42)


def main():
    key = bytes(range(64))
    plaintext = bytes(range(16))

    OUTPUT.parent.mkdir(parents=True, exist_ok=True)

    lines = [
        "# Vecteurs de reference Python",
        "# Format : packet_type:chiffre_hex",
    ]

    for packet_type in PACKET_TYPES:
        ciphertext = encrypt(key, packet_type, plaintext)
        lines.append(f"{packet_type}:{ciphertext.hex()}")

    OUTPUT.write_text(
        "\n".join(lines) + "\n",
        encoding="ascii",
    )

    print(f"{len(PACKET_TYPES)} vecteurs generes.")
    print(f"Fichier : {OUTPUT}")


if __name__ == "__main__":
    main()
