"""
Fenêtre d'amélioration des armes et équipements (touche U).

À gauche, la liste des armes et équipements du joueur ; à droite, le détail
de l'objet choisi : niveau, matériau, durabilité, stats et progression.

Deux boutons :

    Améliorer (argent)  : 10 par niveau. La première coûte 100, chacune
                          coûte ensuite 1,1 fois la précédente. N'augmente
                          que la durabilité.
    Monter de niveau    : possible après les 10 améliorations avec de
                          l'argent ; consomme 30 x niveau objets
                          « amélioration » du type de l'objet.

Les stats n'augmentent qu'à la montée de niveau : toutes les stats
principales de l'objet et une stat au hasard.

Réseau : la fenêtre ne connaît pas le socket. Elle reçoit une fonction
`send(dict)` qui envoie un UPGRADE_REQUEST, et la fenêtre de jeu lui remet
chaque UPGRADE_RESPONSE décodé via `handle_response(dict)`.

Les requêtes et réponses sont décrites dans `network/amelioration_api.rs`.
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
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
)

# Réponse attendue du serveur (en millisecondes) avant d'abandonner l'attente
DELAI_REPONSE_MS = 10_000

# Ordre d'affichage des stats
ORDRE_STATS = [
    "FOR", "DEX", "DEF", "CON", "INT", "SAG", "CHA",
    "HP_max", "Mana_max", "portee", "precision", "vitesse",
]

NOMS_STATS = {
    "portee": "Portée",
    "precision": "Précision",
    "vitesse": "Vitesse",
}


# =================================================================
# OUTILS D'AFFICHAGE (sans Qt, faciles à tester)
# =================================================================

def format_nombre(valeur) -> str:
    """12345 -> « 12 345 »."""

    try:
        return f"{int(valeur):,}".replace(",", " ")
    except (TypeError, ValueError):
        return "?"


def nom_stat(stat: str) -> str:
    return NOMS_STATS.get(stat, stat)


def lignes_stats(etat: dict) -> list[str]:
    """Une ligne par stat non nulle ; les stats principales sont marquées *."""

    stats = etat.get("stats") or {}
    principales = set(etat.get("stats_principales") or [])

    connues = [s for s in ORDRE_STATS if s in stats]
    autres = sorted(s for s in stats if s not in ORDRE_STATS)

    return [
        f"{nom_stat(s)} : {format_nombre(stats[s])}" + ("  *" if s in principales else "")
        for s in connues + autres
    ]


def texte_gains(gains: dict) -> str:
    """{'FOR': 3, 'DEX': 3} -> « +3 FOR, +3 DEX »."""

    return ", ".join(f"+{format_nombre(v)} {nom_stat(k)}" for k, v in gains.items())


def texte_detail(etat: dict) -> str:
    """Texte du panneau de droite pour un objet."""

    marque = " - ".join(x for x in (etat.get("rarete"), etat.get("rang")) if x)

    lignes = [
        f"{etat.get('nom', '?')}" + (f"  [{marque}]" if marque else ""),
        f"{etat.get('categorie_nom', '')}  |  matériau : {etat.get('materiau', '?')}",
        f"Niveau {etat.get('niveau', 1)}",
        f"Durabilité : {format_nombre(etat.get('durabilite'))} / "
        f"{format_nombre(etat.get('durabilite_max'))}",
        "",
        "Stats  (* = principale) :",
    ]

    lignes += ["   " + ligne for ligne in lignes_stats(etat)] or ["   aucune"]

    faites = etat.get("ameliorations_argent", 0)
    requises = etat.get("ameliorations_argent_requises", 10)
    cout = etat.get("cout_argent")

    lignes += [
        "",
        f"Améliorations avec de l'argent : {faites} / {requises}  (durabilité)",
        "Prochaine : " + (f"{format_nombre(cout)}" if cout is not None else "terminées"),
        "",
        f"Niveau {etat.get('niveau', 1) + 1} (stats) : "
        f"{format_nombre(etat.get('ameliorations_possedees'))} / "
        f"{format_nombre(etat.get('ameliorations_requises'))} "
        f"« {etat.get('objet_amelioration', '?')} »",
    ]

    return "\n".join(lignes)


def peut_ameliorer_argent(etat: dict | None) -> bool:
    return bool(etat) and etat.get("cout_argent") is not None


def peut_monter_niveau(etat: dict | None) -> bool:
    return bool(etat) and bool(etat.get("peut_monter_niveau"))


# =================================================================
# FENÊTRE
# =================================================================

class UpgradeDialog(QDialog):
    """Fenêtre d'amélioration : liste des objets, détail et deux boutons."""

    ACTIONS_QUI_MODIFIENT = ("money", "level")

    def __init__(self, send: Callable[[dict], None], parent=None) -> None:
        super().__init__(parent)

        self.send = send

        self.setWindowTitle("Amélioration  (Échap pour fermer)")
        self.setWindowModality(Qt.ApplicationModal)
        self.resize(820, 520)

        self._items: list[dict] = []
        self._balance = None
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

        self.lbl_solde = QLabel("Argent : ...")
        racine.addWidget(self.lbl_solde)

        corps = QHBoxLayout()
        racine.addLayout(corps, 1)

        self.table = QTableWidget(0, 4)
        self.table.setHorizontalHeaderLabels(["Objet", "Niv.", "Matériau", "Durabilité"])
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.SingleSelection)
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.verticalHeader().setVisible(False)
        self.table.horizontalHeader().setSectionResizeMode(0, QHeaderView.Stretch)
        self.table.itemSelectionChanged.connect(self._selection_change)
        corps.addWidget(self.table, 3)

        droite = QVBoxLayout()
        corps.addLayout(droite, 2)

        self.lbl_detail = QLabel("Choisissez un objet.")
        self.lbl_detail.setTextFormat(Qt.PlainText)
        self.lbl_detail.setAlignment(Qt.AlignTop | Qt.AlignLeft)
        self.lbl_detail.setWordWrap(True)
        droite.addWidget(self.lbl_detail, 1)

        self.btn_argent = QPushButton("Améliorer (argent)")
        self.btn_argent.clicked.connect(self.ameliorer_argent)
        droite.addWidget(self.btn_argent)

        self.btn_niveau = QPushButton("Monter de niveau")
        self.btn_niveau.clicked.connect(self.monter_niveau)
        droite.addWidget(self.btn_niveau)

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
        """À l'ouverture : liste des objets et solde."""

        self._envoyer({"action": "list"})

    def ameliorer_argent(self) -> None:

        etat = self.etat_selectionne()

        if peut_ameliorer_argent(etat) and not self._en_attente:
            self._envoyer({"action": "money", "stuff_id": etat["stuff_id"]})

    def monter_niveau(self) -> None:

        etat = self.etat_selectionne()

        if peut_monter_niveau(etat) and not self._en_attente:
            self._envoyer({"action": "level", "stuff_id": etat["stuff_id"]})

    # -------------------------------------------------------------
    # RÉPONSES DU SERVEUR
    # -------------------------------------------------------------

    def handle_response(self, data: dict) -> None:

        action = data.get("action", "")

        self._en_attente.discard(action)

        if not self._en_attente:
            self._delai.stop()

        if "balance" in data:
            self._balance = data.get("balance")
            self._maj_solde()

        if not data.get("ok"):
            self.lbl_statut.setText(data.get("message", "Erreur"))
            self._maj_boutons()
            return

        if action == "list":
            self._items = list(data.get("items") or [])
            self.lbl_statut.setText("" if self._items else "Aucune arme ni équipement.")
            self._remplir_table()

        elif action in self.ACTIONS_QUI_MODIFIENT:
            resultat = data.get("resultat") or {}
            etat = resultat.get("etat")

            if etat:
                self._remplacer_etat(etat)

            gains = texte_gains(resultat.get("stats_gagnees") or {})
            message = data.get("message", "")
            self.lbl_statut.setText(f"{message}  ({gains})" if gains else message)

        self._maj_boutons()

    # -------------------------------------------------------------
    # AFFICHAGE
    # -------------------------------------------------------------

    def _maj_solde(self) -> None:

        self.lbl_solde.setText(
            "Argent : "
            + (format_nombre(self._balance) if self._balance is not None else "indisponible")
        )

    def etat_selectionne(self) -> dict | None:

        lignes = self.table.selectionModel().selectedRows() if self.table.selectionModel() else []

        if not lignes:
            return None

        index = lignes[0].row()

        return self._items[index] if 0 <= index < len(self._items) else None

    def _remplir_table(self, garder: int | None = None) -> None:

        if garder is None:
            etat = self.etat_selectionne()
            garder = etat["stuff_id"] if etat else None

        self.table.blockSignals(True)
        self.table.setRowCount(len(self._items))

        ligne_a_garder = -1

        for i, etat in enumerate(self._items):
            valeurs = [
                etat.get("nom", "?"),
                str(etat.get("niveau", 1)),
                etat.get("materiau", ""),
                f"{format_nombre(etat.get('durabilite'))} / {format_nombre(etat.get('durabilite_max'))}",
            ]

            for col, texte in enumerate(valeurs):
                self.table.setItem(i, col, QTableWidgetItem(texte))

            if etat.get("stuff_id") == garder:
                ligne_a_garder = i

        self.table.blockSignals(False)

        if ligne_a_garder >= 0:
            self.table.selectRow(ligne_a_garder)

        self._selection_change()

    def _remplacer_etat(self, nouvel_etat: dict) -> None:

        for i, etat in enumerate(self._items):
            if etat.get("stuff_id") == nouvel_etat.get("stuff_id"):
                self._items[i] = nouvel_etat
                break

        self._remplir_table(garder=nouvel_etat.get("stuff_id"))

    def _selection_change(self) -> None:

        etat = self.etat_selectionne()

        self.lbl_detail.setText(texte_detail(etat) if etat else "Choisissez un objet.")

        self._maj_boutons()

    def _maj_boutons(self) -> None:

        etat = self.etat_selectionne()
        libre = not self._en_attente

        self.btn_argent.setEnabled(libre and peut_ameliorer_argent(etat))
        self.btn_niveau.setEnabled(libre and peut_monter_niveau(etat))

        if etat and peut_ameliorer_argent(etat):
            self.btn_argent.setText(f"Améliorer ({format_nombre(etat['cout_argent'])} d'argent)")
        else:
            self.btn_argent.setText("Améliorer (argent)")

    def closeEvent(self, event) -> None:

        self._delai.stop()

        super().closeEvent(event)
