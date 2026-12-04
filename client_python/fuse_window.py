"""
Fenêtre de fusion d'objets (touche F).

On choisit un objet de base (celui qui est conservé), puis un second objet
de MÊME rareté, de MÊME rang, de MÊME matière (matériau) et du même type
(même emplacement). La fusion donne un seul objet de rang supérieur :

    - niveau 1 et durabilité normale de son nouveau rang ;
    - les buffs des deux objets sont conservés ;
    - le second objet disparaît.

La fenêtre montre le résultat avant de fusionner.

Réseau : la fenêtre ne connaît pas le socket. Elle reçoit une fonction
`send(dict)` qui envoie un FUSE_REQUEST, et la fenêtre de jeu lui remet
chaque FUSE_RESPONSE décodé via `handle_response(dict)`.

Les requêtes et réponses sont décrites dans `network/fusion_api.rs`.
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
    QMessageBox,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
)

from .upgrade_window import format_nombre, nom_stat, ORDRE_STATS

# Réponse attendue du serveur (en millisecondes) avant d'abandonner l'attente
DELAI_REPONSE_MS = 10_000

RANG_MAXIMUM = "SSS"


# =================================================================
# OUTILS D'AFFICHAGE ET RÈGLES (sans Qt, faciles à tester)
# =================================================================

def peut_etre_base(objet: dict) -> bool:
    """Un objet de base doit avoir une rareté et un rang, et ne pas être au
    rang maximum."""

    return (
        bool(objet.get("rarete"))
        and bool(objet.get("rang"))
        and objet.get("rang") != RANG_MAXIMUM
    )


def compatibles(base: dict | None, objets: list[dict]) -> list[dict]:
    """Objets qu'on peut fusionner avec `base` : même rareté, même rang,
    même matière, même emplacement, et pas `base` lui-même."""

    if not base or not peut_etre_base(base):
        return []

    return [
        o
        for o in objets
        if o.get("stuff_id") != base.get("stuff_id")
        and o.get("rarete") == base.get("rarete")
        and o.get("rang") == base.get("rang")
        and o.get("materiau") == base.get("materiau")
        and o.get("emplacement") == base.get("emplacement")
    ]


def _stats_triees(stats: dict) -> list[str]:
    return [s for s in ORDRE_STATS if s in stats] + sorted(s for s in stats if s not in ORDRE_STATS)


def texte_stats(stats: dict) -> str:
    """{'FOR': 3, 'DEX': 2} -> « FOR 3, DEX 2 »."""

    if not stats:
        return "aucune"

    return ", ".join(f"{nom_stat(s)} {format_nombre(stats[s])}" for s in _stats_triees(stats))


def texte_objet(objet: dict) -> str:
    """Description courte d'un objet de la liste."""

    return (
        f"{objet.get('nom', '?')}  [{objet.get('rarete', '?')} - {objet.get('rang', '?')}]  "
        f"{objet.get('materiau', '')}  niv {objet.get('niveau', 1)}"
    )


def texte_apercu(apercu: dict | None) -> str:
    """Texte du résultat de la fusion."""

    if not apercu:
        return "Choisissez un objet de base puis un second objet."

    buffs = {s: v for s, v in (apercu.get("buffs_conserves") or {}).items() if v > 0}

    return "\n".join([
        f"Résultat : {apercu.get('nom', '?')}  [{apercu.get('rarete', '?')}]",
        f"Rang {apercu.get('rang_avant', '?')} -> {apercu.get('rang_apres', '?')}",
        f"Niveau {apercu.get('niveau', 1)}  |  durabilité "
        f"{format_nombre(apercu.get('durabilite_max'))}",
        "Stats : " + texte_stats(apercu.get("stats") or {}),
        "Buffs conservés : " + texte_stats(buffs),
    ])


# =================================================================
# FENÊTRE
# =================================================================

class FuseDialog(QDialog):
    """Fenêtre de fusion : objet de base, second objet, aperçu."""

    def __init__(self, send: Callable[[dict], None], parent=None) -> None:
        super().__init__(parent)

        self.send = send

        self.setWindowTitle("Fusion  (Échap pour fermer)")
        self.setWindowModality(Qt.ApplicationModal)
        self.resize(900, 560)

        self._objets: list[dict] = []
        self._compatibles: list[dict] = []
        self._apercu: dict | None = None
        self._apercu_pour: tuple[int, int] | None = None
        self._en_attente: set[str] = set()

        # Remplaçable (tests) : demande de confirmation avant de fusionner.
        self.confirmer: Callable[[str], bool] = self._confirmer_par_boite

        self._delai = QTimer(self)
        self._delai.setSingleShot(True)
        self._delai.timeout.connect(self._delai_depasse)

        self._construire()
        self._maj_boutons()

    # -------------------------------------------------------------
    # CONSTRUCTION
    # -------------------------------------------------------------

    def _tableau(self) -> QTableWidget:

        table = QTableWidget(0, 4)
        table.setHorizontalHeaderLabels(["Objet", "Rareté - rang", "Matière", "Niv."])
        table.setSelectionBehavior(QAbstractItemView.SelectRows)
        table.setSelectionMode(QAbstractItemView.SingleSelection)
        table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        table.verticalHeader().setVisible(False)
        table.horizontalHeader().setSectionResizeMode(0, QHeaderView.Stretch)

        return table

    def _construire(self) -> None:

        racine = QVBoxLayout(self)

        consigne = QLabel(
            "Fusionnez deux objets de même rareté, de même rang, de même matière et du même type : "
            "vous obtenez un seul objet de rang supérieur (niveau 1, durabilité "
            "normale) qui garde les buffs des deux."
        )
        consigne.setWordWrap(True)
        racine.addWidget(consigne)

        corps = QHBoxLayout()
        racine.addLayout(corps, 1)

        gauche = QVBoxLayout()
        corps.addLayout(gauche, 1)
        gauche.addWidget(QLabel("1. Objet de base (conservé) :"))
        self.table_base = self._tableau()
        self.table_base.itemSelectionChanged.connect(self._base_change)
        gauche.addWidget(self.table_base, 1)

        milieu = QVBoxLayout()
        corps.addLayout(milieu, 1)
        milieu.addWidget(QLabel("2. Objet à fusionner (disparaît) :"))
        self.table_autre = self._tableau()
        self.table_autre.itemSelectionChanged.connect(self._autre_change)
        milieu.addWidget(self.table_autre, 1)

        droite = QVBoxLayout()
        corps.addLayout(droite, 1)
        droite.addWidget(QLabel("Résultat :"))

        self.lbl_apercu = QLabel(texte_apercu(None))
        self.lbl_apercu.setTextFormat(Qt.PlainText)
        self.lbl_apercu.setWordWrap(True)
        self.lbl_apercu.setAlignment(Qt.AlignTop | Qt.AlignLeft)
        droite.addWidget(self.lbl_apercu, 1)

        self.btn_fusionner = QPushButton("Fusionner")
        self.btn_fusionner.clicked.connect(self.fusionner)
        droite.addWidget(self.btn_fusionner)

        self.lbl_statut = QLabel("")
        self.lbl_statut.setWordWrap(True)
        racine.addWidget(self.lbl_statut)

    # -------------------------------------------------------------
    # RÉSEAU
    # -------------------------------------------------------------

    def _envoyer(self, requete: dict) -> None:

        action = requete["action"]

        self._en_attente.add(action)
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
        """À l'ouverture : liste des objets."""

        self._envoyer({"action": "list"})

    # -------------------------------------------------------------
    # SÉLECTION
    # -------------------------------------------------------------

    @staticmethod
    def _selection(table: QTableWidget, objets: list[dict]) -> dict | None:

        modele = table.selectionModel()
        lignes = modele.selectedRows() if modele else []

        if not lignes:
            return None

        index = lignes[0].row()

        return objets[index] if 0 <= index < len(objets) else None

    def base_selectionnee(self) -> dict | None:
        return self._selection(self.table_base, self._objets)

    def autre_selectionne(self) -> dict | None:
        return self._selection(self.table_autre, self._compatibles)

    def _remplir(self, table: QTableWidget, objets: list[dict], garder: int | None) -> None:

        table.blockSignals(True)
        table.setRowCount(len(objets))

        ligne_a_garder = -1

        for i, o in enumerate(objets):
            valeurs = [
                o.get("nom", "?"),
                f"{o.get('rarete') or '-'} - {o.get('rang') or '-'}",
                o.get("materiau") or "-",
                str(o.get("niveau", 1)),
            ]

            for col, texte in enumerate(valeurs):
                table.setItem(i, col, QTableWidgetItem(texte))

            if o.get("stuff_id") == garder:
                ligne_a_garder = i

        table.blockSignals(False)
        table.clearSelection()

        if ligne_a_garder >= 0:
            table.selectRow(ligne_a_garder)

    def _base_change(self) -> None:

        base = self.base_selectionnee()

        self._compatibles = compatibles(base, self._objets)
        self._remplir(self.table_autre, self._compatibles, None)

        if base and not peut_etre_base(base):
            self.lbl_statut.setText(
                "Cet objet n'a pas de rang ou est déjà au rang maximum."
                if base.get("rarete") else "Cet objet n'a ni rareté ni rang."
            )
        elif base and not self._compatibles:
            self.lbl_statut.setText(
                "Aucun autre objet de même rareté, de même rang, de même matière et du même type."
            )
        else:
            self.lbl_statut.setText("")

        self._autre_change()

    def _autre_change(self) -> None:

        base = self.base_selectionnee()
        autre = self.autre_selectionne()

        self._apercu = None
        self._apercu_pour = None
        self.lbl_apercu.setText(texte_apercu(None))

        if base and autre:
            self._apercu_pour = (base["stuff_id"], autre["stuff_id"])
            self._envoyer({"action": "preview", "base": base["stuff_id"], "autre": autre["stuff_id"]})

        self._maj_boutons()

    # -------------------------------------------------------------
    # FUSION
    # -------------------------------------------------------------

    def _confirmer_par_boite(self, message: str) -> bool:

        reponse = QMessageBox.question(
            self,
            "Fusion",
            message,
            QMessageBox.Yes | QMessageBox.No,
            QMessageBox.No,
        )

        return reponse == QMessageBox.Yes

    def fusionner(self) -> None:

        base = self.base_selectionnee()
        autre = self.autre_selectionne()

        if not (base and autre and self._apercu and not self._en_attente):
            return

        message = (
            f"Fusionner « {autre['nom']} » dans « {base['nom']} » ?\n"
            f"« {autre['nom']} » disparaîtra. Rang {self._apercu['rang_avant']} -> "
            f"{self._apercu['rang_apres']}, niveau 1."
        )

        if self.confirmer(message):
            self._envoyer({"action": "fuse", "base": base["stuff_id"], "autre": autre["stuff_id"]})

    # -------------------------------------------------------------
    # RÉPONSES DU SERVEUR
    # -------------------------------------------------------------

    def handle_response(self, data: dict) -> None:

        action = data.get("action", "")

        self._en_attente.discard(action)

        if not self._en_attente:
            self._delai.stop()

        if not data.get("ok"):
            # Une sélection refusée par le serveur (ex. règle non vue côté
            # client) : on l'affiche, sans aperçu.
            self.lbl_statut.setText(data.get("message", "Erreur"))
            self._maj_boutons()
            return

        if action == "list":
            self._objets = list(data.get("objets") or [])
            self._recharger_tables()
            self.lbl_statut.setText("" if self._objets else "Aucune arme ni équipement.")

        elif action == "preview":
            # On ignore une réponse périmée (sélection changée entre-temps).
            if (data.get("base"), data.get("autre")) == self._apercu_pour:
                self._apercu = data.get("apercu")
                self.lbl_apercu.setText(texte_apercu(self._apercu))
                self.lbl_statut.setText("")

        elif action == "fuse":
            self.lbl_statut.setText(data.get("message", "Fusion réussie"))
            self._apercu = None
            self._apercu_pour = None
            self.lbl_apercu.setText(texte_apercu(None))
            # Les objets ont changé : on relit la liste.
            self._envoyer({"action": "list"})

        self._maj_boutons()

    def _recharger_tables(self) -> None:

        base = self.base_selectionnee()
        garder = base["stuff_id"] if base else None

        self._remplir(self.table_base, self._objets, garder)
        self._base_change()

    # -------------------------------------------------------------
    # BOUTONS
    # -------------------------------------------------------------

    def _maj_boutons(self) -> None:

        self.btn_fusionner.setEnabled(
            not self._en_attente
            and self._apercu is not None
            and self.base_selectionnee() is not None
            and self.autre_selectionne() is not None
        )

    def closeEvent(self, event) -> None:

        self._delai.stop()

        super().closeEvent(event)
