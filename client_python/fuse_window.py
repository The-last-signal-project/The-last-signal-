"""
Fenêtre de fusion d'objets et de montée de rareté (touche F).

Deux onglets :

    Fusion  : voir ci-dessous.
    Rareté  : on augmente la rareté d'un objet en consommant des ManaStone du
              RANG de l'objet. Chaque rareté visée coûte plus que la
              précédente (5 ManaStone x le palier : 5, 10, 15, 20, 25, 30).
              L'objet garde son niveau, son rang et ses stats ; il gagne la
              durabilité de la nouvelle rareté et une stat bonus de plus.

On choisit un objet de base (celui qui est conservé), puis un second objet
de MÊME rareté, de MÊME rang, de MÊME matière (matériau) et du même type
(même emplacement). La fusion donne un seul objet de rang supérieur :

    - niveau 1 et durabilité normale de son nouveau rang ;
    - les stats des deux objets s'additionnent (FOR 5 + FOR 3 = FOR 8) ;
    - le second objet disparaît.

Chaque objet des deux listes a un bouton « Détails » qui affiche ses
caractéristiques (niveau, matière, durabilité, toutes ses stats) dans le
panneau de droite. La fenêtre montre aussi le résultat avant de fusionner.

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
    QFrame,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QMessageBox,
    QWidget,
    QPushButton,
    QTabWidget,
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


def texte_caracteristiques(objet: dict | None) -> str:
    """Caractéristiques d'un objet (panneau « Détails »), une stat par ligne."""

    if not objet:
        return "Cliquez sur « Détails » à côté d'un objet pour voir ses caractéristiques."

    marque = " - ".join(x for x in (objet.get("rarete"), objet.get("rang")) if x)

    lignes = [
        objet.get("nom", "?") + (f"  [{marque}]" if marque else ""),
        f"Type : {objet.get('emplacement_nom') or 'inconnu'}",
        f"Matière : {objet.get('materiau') or '-'}",
        f"Niveau : {objet.get('niveau', 1)}",
        f"Durabilité : {format_nombre(objet.get('durabilite'))} / "
        f"{format_nombre(objet.get('durabilite_max'))}",
        "",
        "Stats :",
    ]

    stats = objet.get("stats") or {}

    if stats:
        lignes += [f"   {nom_stat(s)} : {format_nombre(stats[s])}" for s in _stats_triees(stats)]
    else:
        lignes.append("   aucune")

    if objet.get("equipe"):
        lignes += ["", "(équipé)"]

    return "\n".join(lignes)


def lignes_addition(apercu: dict) -> list[str]:
    """Une ligne par stat : « FOR : 5 + 3 = 8 ». Une stat que l'un des deux
    objets n'a pas compte pour 0 de son côté."""

    base = apercu.get("stats_base") or {}
    autre = apercu.get("stats_autre") or {}
    total = apercu.get("stats") or {}

    noms = _stats_triees({**base, **autre, **total})

    if not noms:
        return ["   aucune stat"]

    return [
        f"   {nom_stat(s)} : {format_nombre(base.get(s, 0))} + "
        f"{format_nombre(autre.get(s, 0))} = {format_nombre(total.get(s, 0))}"
        for s in noms
    ]


def texte_stock(manastones: dict | None) -> str:
    """Stock de ManaStone par rang : « G 0 | F 2 | E 15 ... »."""

    if not manastones:
        return "ManaStone possédées : aucune"

    ordre = ["G", "F", "E", "D", "C", "B", "A", "S", "SS", "SSS"]

    return "ManaStone possédées : " + " | ".join(
        f"{rang} {format_nombre(manastones.get(rang, 0))}" for rang in ordre
    )


def peut_monter_rarete(apercu: dict | None) -> bool:
    """Assez de ManaStone du rang de l'objet pour le palier suivant."""

    return bool(apercu) and (apercu.get("possedees") or 0) >= (apercu.get("requises") or 1)


def texte_cout_rarete(apercu: dict | None) -> str:
    """Coût et résultat de la montée de rareté de l'objet choisi."""

    if not apercu:
        return "Choisissez un objet pour voir le coût de la montée de rareté."

    requises = apercu.get("requises", 0)
    possedees = apercu.get("possedees", 0)
    pierre = apercu.get("manastone", "ManaStone")

    if possedees >= requises:
        stock = f"vous en avez {format_nombre(possedees)}"
    else:
        stock = (
            f"vous en avez {format_nombre(possedees)}, "
            f"il vous en manque {format_nombre(requises - possedees)}"
        )

    ajoutees = apercu.get("stats_bonus_ajoutees", 0)

    return "\n".join([
        f"{apercu.get('nom', '?')}  (rang {apercu.get('rang', '?')})",
        f"Rareté : {apercu.get('rarete_avant', '?')} -> {apercu.get('rarete_apres', '?')}",
        "",
        f"Coût : {format_nombre(requises)} × {pierre}  ({stock})",
        "",
        f"Durabilité max : {format_nombre(apercu.get('durabilite_max_apres'))}",
        f"Stats bonus ajoutées (tirées au hasard) : {ajoutees}",
        "Le niveau, le rang et les stats de l'objet sont conservés.",
    ])


def texte_apercu(apercu: dict | None) -> str:
    """Texte du résultat de la fusion."""

    if not apercu:
        return "Choisissez un objet de base puis un second objet."

    return "\n".join([
        f"Résultat : {apercu.get('nom', '?')}  [{apercu.get('rarete', '?')}]",
        f"Rang {apercu.get('rang_avant', '?')} -> {apercu.get('rang_apres', '?')}",
        f"Niveau {apercu.get('niveau', 1)}  |  durabilité "
        f"{format_nombre(apercu.get('durabilite_max'))}",
        "",
        "Stats additionnées (objet de base + autre objet = résultat) :",
        *lignes_addition(apercu),
    ])


# =================================================================
# FENÊTRE
# =================================================================

class FuseDialog(QDialog):
    """Fenêtre de fusion : objet de base, second objet, aperçu."""

    def __init__(self, send: Callable[[dict], None], parent=None) -> None:
        super().__init__(parent)

        self.send = send

        self.setWindowTitle("Fusion et rareté  (Échap pour fermer)")
        self.setWindowModality(Qt.ApplicationModal)
        self.resize(980, 680)

        self._objets: list[dict] = []
        self._detail_id: int | None = None
        self._manastones: dict = {}
        self._rarete_apercu: dict | None = None
        self._rarete_pour: int | None = None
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

        table = QTableWidget(0, 5)
        table.setHorizontalHeaderLabels(["Objet", "Rareté - rang", "Matière", "Niv.", ""])
        table.setSelectionBehavior(QAbstractItemView.SelectRows)
        table.setSelectionMode(QAbstractItemView.SingleSelection)
        table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        table.verticalHeader().setVisible(False)
        table.horizontalHeader().setSectionResizeMode(0, QHeaderView.Stretch)
        table.horizontalHeader().setSectionResizeMode(1, QHeaderView.ResizeToContents)
        table.horizontalHeader().setSectionResizeMode(4, QHeaderView.ResizeToContents)

        return table

    def _construire(self) -> None:

        racine = QVBoxLayout(self)

        onglets = QTabWidget()
        racine.addWidget(onglets, 1)

        page_fusion = QWidget()
        fusion = QVBoxLayout(page_fusion)
        onglets.addTab(page_fusion, "Fusion")

        consigne = QLabel(
            "Fusionnez deux objets de même rareté, de même rang, de même matière et du même type : "
            "vous obtenez un seul objet de rang supérieur (niveau 1, durabilité "
            "normale) dont les stats sont la somme de celles des deux."
        )
        consigne.setWordWrap(True)
        fusion.addWidget(consigne)

        corps = QHBoxLayout()
        fusion.addLayout(corps, 1)

        # À gauche : les deux listes, l'une sous l'autre.
        gauche = QVBoxLayout()
        corps.addLayout(gauche, 3)

        gauche.addWidget(QLabel("1. Objet de base (conservé) :"))
        self.table_base = self._tableau()
        self.table_base.itemSelectionChanged.connect(self._base_change)
        gauche.addWidget(self.table_base, 1)

        gauche.addWidget(QLabel("2. Objet à fusionner (disparaît) :"))
        self.table_autre = self._tableau()
        self.table_autre.itemSelectionChanged.connect(self._autre_change)
        gauche.addWidget(self.table_autre, 1)

        # À droite : caractéristiques de l'objet choisi, puis résultat.
        droite = QVBoxLayout()
        corps.addLayout(droite, 2)

        droite.addWidget(QLabel("Détails de l'objet :"))

        self.lbl_detail = QLabel(texte_caracteristiques(None))
        self.lbl_detail.setTextFormat(Qt.PlainText)
        self.lbl_detail.setWordWrap(True)
        self.lbl_detail.setAlignment(Qt.AlignTop | Qt.AlignLeft)
        self.lbl_detail.setFrameShape(QFrame.StyledPanel)
        droite.addWidget(self.lbl_detail, 3)

        droite.addWidget(QLabel("Résultat de la fusion :"))

        self.lbl_apercu = QLabel(texte_apercu(None))
        self.lbl_apercu.setTextFormat(Qt.PlainText)
        self.lbl_apercu.setWordWrap(True)
        self.lbl_apercu.setAlignment(Qt.AlignTop | Qt.AlignLeft)
        self.lbl_apercu.setFrameShape(QFrame.StyledPanel)
        droite.addWidget(self.lbl_apercu, 2)

        self.btn_fusionner = QPushButton("Fusionner")
        self.btn_fusionner.clicked.connect(self.fusionner)
        droite.addWidget(self.btn_fusionner)

        self._construire_rarete(onglets)

        self.lbl_statut = QLabel("")
        self.lbl_statut.setWordWrap(True)
        racine.addWidget(self.lbl_statut)

    def _construire_rarete(self, onglets: QTabWidget) -> None:
        """Onglet « Rareté » : liste des objets, coût, bouton."""

        page = QWidget()
        disposition = QVBoxLayout(page)
        onglets.addTab(page, "Rareté (ManaStone)")

        consigne = QLabel(
            "Augmentez la rareté d'un objet avec des ManaStone du rang de l'objet. "
            "Chaque rareté supérieure coûte plus de ManaStone (5 × le palier visé). "
            "L'objet garde son niveau et ses stats, gagne de la durabilité et une stat bonus."
        )
        consigne.setWordWrap(True)
        disposition.addWidget(consigne)

        self.lbl_stock = QLabel(texte_stock(None))
        disposition.addWidget(self.lbl_stock)

        corps = QHBoxLayout()
        disposition.addLayout(corps, 1)

        gauche = QVBoxLayout()
        corps.addLayout(gauche, 3)
        gauche.addWidget(QLabel("Objet à améliorer :"))
        self.table_rarete = self._tableau()
        self.table_rarete.itemSelectionChanged.connect(self._rarete_change)
        gauche.addWidget(self.table_rarete, 1)

        droite = QVBoxLayout()
        corps.addLayout(droite, 2)

        droite.addWidget(QLabel("Détails de l'objet :"))
        self.lbl_detail_rarete = QLabel(texte_caracteristiques(None))
        self.lbl_detail_rarete.setTextFormat(Qt.PlainText)
        self.lbl_detail_rarete.setWordWrap(True)
        self.lbl_detail_rarete.setAlignment(Qt.AlignTop | Qt.AlignLeft)
        self.lbl_detail_rarete.setFrameShape(QFrame.StyledPanel)
        droite.addWidget(self.lbl_detail_rarete, 3)

        droite.addWidget(QLabel("Montée de rareté :"))
        self.lbl_cout_rarete = QLabel(texte_cout_rarete(None))
        self.lbl_cout_rarete.setTextFormat(Qt.PlainText)
        self.lbl_cout_rarete.setWordWrap(True)
        self.lbl_cout_rarete.setAlignment(Qt.AlignTop | Qt.AlignLeft)
        self.lbl_cout_rarete.setFrameShape(QFrame.StyledPanel)
        droite.addWidget(self.lbl_cout_rarete, 3)

        self.btn_rarete = QPushButton("Augmenter la rareté")
        self.btn_rarete.clicked.connect(self.monter_rarete)
        droite.addWidget(self.btn_rarete)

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

        # Retire les anciens boutons « Détails » tout de suite (Qt ne les
        # supprime qu'au prochain tour de boucle : ils resteraient visibles).
        for ligne in range(table.rowCount()):
            ancien = table.cellWidget(ligne, 4)

            if ancien is not None:
                ancien.hide()
                table.removeCellWidget(ligne, 4)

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

            # Un bouton « Détails » par objet.
            bouton = QPushButton("Détails")
            bouton.clicked.connect(lambda _=False, sid=o.get("stuff_id"): self.afficher_details(sid))
            table.setCellWidget(i, 4, bouton)

            if o.get("stuff_id") == garder:
                ligne_a_garder = i

        table.blockSignals(False)
        table.clearSelection()

        if ligne_a_garder >= 0:
            table.selectRow(ligne_a_garder)

    def afficher_details(self, stuff_id: int | None) -> None:
        """Affiche les caractéristiques de l'objet `stuff_id` à droite."""

        objet = next((o for o in self._objets if o.get("stuff_id") == stuff_id), None)

        self._detail_id = objet.get("stuff_id") if objet else None
        self.lbl_detail.setText(texte_caracteristiques(objet))
        self.lbl_detail_rarete.setText(texte_caracteristiques(objet))

    # -------------------------------------------------------------
    # MONTÉE DE RARETÉ
    # -------------------------------------------------------------

    def rarete_selectionnee(self) -> dict | None:
        return self._selection(self.table_rarete, self._objets)

    def _rarete_change(self) -> None:
        """Un objet est choisi dans l'onglet Rareté : on demande son coût."""

        objet = self.rarete_selectionnee()

        if objet is None:
            self._rarete_pour = None
            self._rarete_apercu = None
            self.lbl_cout_rarete.setText(texte_cout_rarete(None))
        elif objet["stuff_id"] != self._rarete_pour:
            self._rarete_pour = objet["stuff_id"]
            self._rarete_apercu = None
            self.lbl_cout_rarete.setText("Calcul du coût...")
            self._envoyer({"action": "rarity_preview", "stuff_id": objet["stuff_id"]})

        self._maj_boutons()

    def monter_rarete(self) -> None:

        objet = self.rarete_selectionnee()
        apercu = self._rarete_apercu

        if not (objet and peut_monter_rarete(apercu) and not self._en_attente):
            return

        message = (
            f"Utiliser {apercu['requises']} × {apercu['manastone']} pour passer "
            f"« {objet['nom']} » de {apercu['rarete_avant']} à {apercu['rarete_apres']} ?"
        )

        if self.confirmer(message):
            self._envoyer({"action": "rarity_up", "stuff_id": objet["stuff_id"]})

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

            if action == "rarity_preview":
                self._rarete_apercu = None
                self.lbl_cout_rarete.setText(data.get("message", "Erreur"))

            self._maj_boutons()
            return

        if action == "list":
            self._objets = list(data.get("objets") or [])
            self._manastones = dict(data.get("manastones") or {})
            self.lbl_stock.setText(texte_stock(self._manastones))
            self._recharger_tables()
            # L'objet détaillé a pu changer (ou disparaître dans la fusion).
            self.afficher_details(self._detail_id)
            self.lbl_statut.setText("" if self._objets else "Aucune arme ni équipement.")

        elif action == "preview":
            # On ignore une réponse périmée (sélection changée entre-temps).
            if (data.get("base"), data.get("autre")) == self._apercu_pour:
                self._apercu = data.get("apercu")
                self.lbl_apercu.setText(texte_apercu(self._apercu))
                self.lbl_statut.setText("")

        elif action == "rarity_preview":
            # On ignore une réponse périmée (objet changé entre-temps).
            if data.get("stuff_id") == self._rarete_pour:
                self._rarete_apercu = data.get("apercu")
                self.lbl_cout_rarete.setText(texte_cout_rarete(self._rarete_apercu))
                self.lbl_statut.setText("")

        elif action == "rarity_up":
            resultat = data.get("resultat") or {}
            ajoutees = ", ".join(nom_stat(s) for s in resultat.get("stats_ajoutees") or [])

            self._manastones = dict(data.get("manastones") or self._manastones)
            self.lbl_stock.setText(texte_stock(self._manastones))
            self.lbl_statut.setText(
                data.get("message", "Rareté augmentée")
                + (f"  (nouvelle stat : {ajoutees})" if ajoutees else "")
            )

            # L'objet a changé : on relit la liste et on recalcule le coût.
            self._rarete_apercu = None
            self._rarete_pour = None
            self._envoyer({"action": "list"})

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

        # Onglet Rareté : on garde l'objet choisi, le coût est redemandé.
        choisi = self.rarete_selectionnee()
        self._remplir(self.table_rarete, self._objets, choisi["stuff_id"] if choisi else None)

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

        self.btn_rarete.setEnabled(
            not self._en_attente
            and self.rarete_selectionnee() is not None
            and peut_monter_rarete(self._rarete_apercu)
        )

    def closeEvent(self, event) -> None:

        self._delai.stop()

        super().closeEvent(event)
