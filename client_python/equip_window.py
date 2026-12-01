"""
Fenêtre d'équipement (touche E).

À gauche, les armes et équipements du joueur ; à droite, ce qui est porté
dans chaque emplacement et le total des bonus de stats.

    Équiper : l'objet choisi prend la place de celui de son emplacement.
    Retirer : enlève l'objet porté à l'emplacement choisi.

Un objet cassé ne donne plus de stats et ne peut pas être équipé.

Réseau : la fenêtre ne connaît pas le socket. Elle reçoit une fonction
`send(dict)` qui envoie un EQUIP_REQUEST, et la fenêtre de jeu lui remet
chaque EQUIP_RESPONSE décodé via `handle_response(dict)`.

Les requêtes et réponses sont décrites dans `network/equipement_api.rs`.
"""

from __future__ import annotations

from typing import Callable

from PySide6.QtCore import Qt, QTimer
from PySide6.QtWidgets import (
    QAbstractItemView,
    QDialog,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QListWidget,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
)

from .upgrade_window import format_nombre, nom_stat, ORDRE_STATS

# Réponse attendue du serveur (en millisecondes) avant d'abandonner l'attente
DELAI_REPONSE_MS = 10_000


# =================================================================
# OUTILS D'AFFICHAGE (sans Qt, faciles à tester)
# =================================================================

def _trier_stats(stats: dict) -> list[str]:
    return [s for s in ORDRE_STATS if s in stats] + sorted(s for s in stats if s not in ORDRE_STATS)


def texte_stats(stats: dict, prefixe: str = "") -> str:
    """{'FOR': 10, 'DEX': 2} -> « FOR 10, DEX 2 »."""

    return prefixe + ", ".join(f"{nom_stat(s)} {format_nombre(stats[s])}" for s in _trier_stats(stats))


def texte_bonus(bonus: dict) -> str:
    """Total des bonus de stats des objets équipés."""

    if not bonus:
        return "Bonus équipés : aucun"

    return texte_stats(bonus, "Bonus équipés : ")


def texte_slot(slot: dict) -> str:
    """Une ligne par emplacement : « Casque : épée ... » ou « (vide) »."""

    return f"{slot.get('nom', '?')} : {slot.get('objet') or '(vide)'}"


def texte_detail(objet: dict | None) -> str:
    if not objet:
        return "Choisissez un objet."

    marque = " - ".join(x for x in (objet.get("rarete"), objet.get("rang")) if x)

    lignes = [
        objet.get("nom", "?") + (f"  [{marque}]" if marque else ""),
        f"Niveau {objet.get('niveau', 1)}  |  matériau : {objet.get('materiau', '?')}",
        f"Emplacement : {objet.get('emplacement_nom') or 'inconnu'}",
        f"Durabilité : {format_nombre(objet.get('durabilite'))} / "
        f"{format_nombre(objet.get('durabilite_max'))}",
    ]

    stats = objet.get("stats") or {}
    lignes.append(texte_stats(stats, "Stats : ") if stats else "Stats : aucune")

    if objet.get("equipe"):
        lignes.append("(équipé)")
    elif (objet.get("durabilite") or 0) <= 0:
        lignes.append("(cassé : ne peut pas être équipé)")

    return "\n".join(lignes)


def peut_equiper(objet: dict | None) -> bool:
    return (
        bool(objet)
        and not objet.get("equipe")
        and objet.get("emplacement") is not None
        and (objet.get("durabilite") or 0) > 0
    )


# =================================================================
# FENÊTRE
# =================================================================

class EquipDialog(QDialog):
    """Fenêtre d'équipement : objets, emplacements et bonus."""

    def __init__(self, send: Callable[[dict], None], parent=None) -> None:
        super().__init__(parent)

        self.send = send

        self.setWindowTitle("Équipement  (Échap pour fermer)")
        self.setWindowModality(Qt.ApplicationModal)
        self.resize(860, 540)

        self._etat: dict = {"objets": [], "emplacements": [], "bonus": {}}
        self._en_attente: set[str] = set()

        self._delai = QTimer(self)
        self._delai.setSingleShot(True)
        self._delai.timeout.connect(self._delai_depasse)

        self._construire()
        self._maj_boutons()

    # -------------------------------------------------------------
    # CONSTRUCTION
    # -------------------------------------------------------------

    def _construire(self) -> None:

        racine = QVBoxLayout(self)
        corps = QHBoxLayout()
        racine.addLayout(corps, 1)

        gauche = QVBoxLayout()
        corps.addLayout(gauche, 3)

        self.table = QTableWidget(0, 5)
        self.table.setHorizontalHeaderLabels(["Objet", "Niv.", "Matériau", "Durabilité", "Équipé"])
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.SingleSelection)
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.verticalHeader().setVisible(False)
        self.table.horizontalHeader().setSectionResizeMode(0, QHeaderView.Stretch)
        self.table.itemSelectionChanged.connect(self._selection_change)
        gauche.addWidget(self.table, 1)

        self.lbl_detail = QLabel("Choisissez un objet.")
        self.lbl_detail.setTextFormat(Qt.PlainText)
        self.lbl_detail.setWordWrap(True)
        self.lbl_detail.setAlignment(Qt.AlignTop | Qt.AlignLeft)
        gauche.addWidget(self.lbl_detail)

        self.btn_equiper = QPushButton("Équiper")
        self.btn_equiper.clicked.connect(self.equiper)
        gauche.addWidget(self.btn_equiper)

        droite = QVBoxLayout()
        corps.addLayout(droite, 2)

        droite.addWidget(QLabel("Porté :"))

        self.liste_slots = QListWidget()
        self.liste_slots.itemSelectionChanged.connect(self._maj_boutons)
        droite.addWidget(self.liste_slots, 1)

        self.btn_retirer = QPushButton("Retirer")
        self.btn_retirer.clicked.connect(self.retirer)
        droite.addWidget(self.btn_retirer)

        self.lbl_bonus = QLabel("Bonus équipés : aucun")
        self.lbl_bonus.setTextFormat(Qt.PlainText)
        self.lbl_bonus.setWordWrap(True)
        droite.addWidget(self.lbl_bonus)

        self.lbl_statut = QLabel("")
        self.lbl_statut.setWordWrap(True)
        racine.addWidget(self.lbl_statut)

    # -------------------------------------------------------------
    # RÉSEAU
    # -------------------------------------------------------------

    def _envoyer(self, requete: dict) -> None:

        action = requete["action"]

        self._en_attente.add(action)
        self.lbl_statut.setText("En attente du serveur...")
        self._delai.start(DELAI_REPONSE_MS)

        try:
            self.send(requete)
        except Exception as exc:  # réseau coupé : on ne bloque pas l'écran
            self._en_attente.discard(action)
            self.lbl_statut.setText(f"Envoi impossible : {exc}")

        self._maj_boutons()

    def _delai_depasse(self) -> None:

        self._en_attente.clear()
        self.lbl_statut.setText("Pas de réponse du serveur.")
        self._maj_boutons()

    def demander_donnees_initiales(self) -> None:
        """À l'ouverture : objets, emplacements et bonus."""

        self._envoyer({"action": "list"})

    def objet_selectionne(self) -> dict | None:

        modele = self.table.selectionModel()
        lignes = modele.selectedRows() if modele else []

        if not lignes:
            return None

        index = lignes[0].row()
        objets = self._etat.get("objets") or []

        return objets[index] if 0 <= index < len(objets) else None

    def slot_selectionne(self) -> dict | None:

        index = self.liste_slots.currentRow()
        slots = self._etat.get("emplacements") or []

        return slots[index] if 0 <= index < len(slots) else None

    def equiper(self) -> None:

        objet = self.objet_selectionne()

        if peut_equiper(objet) and not self._en_attente:
            self._envoyer({"action": "equip", "stuff_id": objet["stuff_id"]})

    def retirer(self) -> None:

        slot = self.slot_selectionne()

        if slot and slot.get("stuff_id") is not None and not self._en_attente:
            self._envoyer({"action": "unequip", "emplacement": slot["emplacement"]})

    # -------------------------------------------------------------
    # RÉPONSES DU SERVEUR
    # -------------------------------------------------------------

    def handle_response(self, data: dict) -> None:

        action = data.get("action", "")

        self._en_attente.discard(action)

        if not self._en_attente:
            self._delai.stop()

        if not data.get("ok"):
            self.lbl_statut.setText(data.get("message", "Erreur"))
            self._maj_boutons()
            return

        if isinstance(data.get("etat"), dict):
            self._etat = data["etat"]
            self._afficher()

        self.lbl_statut.setText(
            data.get("message", "")
            if action != "list" or self._etat.get("objets")
            else "Aucune arme ni équipement."
        )

        self._maj_boutons()

    # -------------------------------------------------------------
    # AFFICHAGE
    # -------------------------------------------------------------

    def _afficher(self) -> None:

        objet = self.objet_selectionne()
        garder = objet["stuff_id"] if objet else None
        slot = self.slot_selectionne()
        garder_slot = slot["emplacement"] if slot else None

        objets = self._etat.get("objets") or []

        self.table.blockSignals(True)
        self.table.setRowCount(len(objets))

        ligne_a_garder = -1

        for i, o in enumerate(objets):
            valeurs = [
                o.get("nom", "?"),
                str(o.get("niveau", 1)),
                o.get("materiau", ""),
                f"{format_nombre(o.get('durabilite'))} / {format_nombre(o.get('durabilite_max'))}",
                "oui" if o.get("equipe") else "",
            ]

            for col, texte in enumerate(valeurs):
                self.table.setItem(i, col, QTableWidgetItem(texte))

            if o.get("stuff_id") == garder:
                ligne_a_garder = i

        self.table.blockSignals(False)

        if ligne_a_garder >= 0:
            self.table.selectRow(ligne_a_garder)

        self.liste_slots.blockSignals(True)
        self.liste_slots.clear()

        ligne_slot = -1

        for i, s in enumerate(self._etat.get("emplacements") or []):
            self.liste_slots.addItem(texte_slot(s))

            if s.get("emplacement") == garder_slot:
                ligne_slot = i

        self.liste_slots.blockSignals(False)

        if ligne_slot >= 0:
            self.liste_slots.setCurrentRow(ligne_slot)

        self.lbl_bonus.setText(texte_bonus(self._etat.get("bonus") or {}))

        self._selection_change()

    def _selection_change(self) -> None:

        self.lbl_detail.setText(texte_detail(self.objet_selectionne()))

        self._maj_boutons()

    def _maj_boutons(self) -> None:

        libre = not self._en_attente
        slot = self.slot_selectionne()

        self.btn_equiper.setEnabled(libre and peut_equiper(self.objet_selectionne()))
        self.btn_retirer.setEnabled(libre and bool(slot) and slot.get("stuff_id") is not None)

    def closeEvent(self, event) -> None:

        self._delai.stop()

        super().closeEvent(event)
