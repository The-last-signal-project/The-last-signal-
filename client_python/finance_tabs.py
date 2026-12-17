"""Onglets « Banque » et « Wall Street » de la fenêtre du marché."""

import time

from PySide6.QtCore import Qt, QTimer
from PySide6.QtGui import QColor, QPainter, QPen
from PySide6.QtWidgets import (
    QAbstractItemView, QComboBox, QHBoxLayout, QHeaderView, QLabel, QLineEdit,
    QPushButton, QSpinBox, QTableWidget, QTableWidgetItem, QTabWidget, QTextEdit,
    QVBoxLayout, QWidget,
)


class BanqueOnglet(QWidget):
    """Prêts, remboursements et placements. Le serveur fait tous les calculs."""

    def __init__(self, send, parent=None):
        super().__init__(parent)
        self.send = send
        page = QVBoxLayout(self)

        self.lbl_solde = QLabel("Dette : ...    Investi : ...")
        self.montant = QSpinBox()
        self.montant.setRange(1, 1_000_000_000)
        self.montant.setValue(100)
        self.message = QLabel("")

        page.addWidget(QLabel("Prêt : intérêts 10 % (5 % admin). Placement : +2 % par jour."))
        page.addWidget(self.lbl_solde)

        self.lbl_placement = QLabel("Aucun investissement.")
        page.addWidget(self.lbl_placement)
        self.table_prets = QTableWidget(0, 3)
        self.table_prets.setHorizontalHeaderLabels(["Emprunté", "Taux", "Reste à payer"])
        self.table_prets.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table_prets.horizontalHeader().setSectionResizeMode(QHeaderView.Stretch)
        page.addWidget(QLabel("Prêts en cours :"))
        page.addWidget(self.table_prets, 1)

        ligne = QHBoxLayout()
        ligne.addWidget(QLabel("Montant"))
        ligne.addWidget(self.montant)
        for texte, action in (
            ("Emprunter", "bank_borrow"), ("Rembourser", "bank_repay"),
            ("Investir", "bank_invest"), ("Retirer le placement", "bank_withdraw"),
        ):
            bouton = QPushButton(texte)
            bouton.setAutoDefault(False)
            bouton.clicked.connect(lambda _=False, a=action: self.envoyer(a))
            ligne.addWidget(bouton)
        page.addLayout(ligne)
        page.addWidget(self.message)

    def envoyer(self, action):
        self.send({"action": action, "montant": self.montant.value()})

    def actualiser(self):
        self.send({"action": "bank_info"})

    def recevoir(self, data):
        self.message.setText(data.get("message", ""))
        if data.get("ok"):
            self.lbl_solde.setText(f"Dette : {data['dette']}    Investi : {data['investi']}")
            placement = data.get("placement")
            if placement:
                self.lbl_placement.setText(
                    f"Investissement : capital {placement['capital']}, "
                    f"valeur actuelle {data['investi']}"
                )
            else:
                self.lbl_placement.setText("Aucun investissement.")
            prets = data.get("prets", [])
            self.table_prets.setRowCount(len(prets))
            for i, p in enumerate(prets):
                for j, v in enumerate((p["emprunte"], f"{p['taux']} %", p["reste"])):
                    self.table_prets.setItem(i, j, QTableWidgetItem(str(v)))


class Graphique(QWidget):
    """Courbe des derniers cours, avec prix moyen et ordres en attente."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setMinimumHeight(120)
        self.cours = []
        self.reperes = []        # (prix, libellé, couleur)

    def definir(self, cours, reperes):
        self.cours, self.reperes = cours, reperes
        self.update()

    def paintEvent(self, event):
        p = QPainter(self)
        p.fillRect(self.rect(), QColor(20, 24, 32))
        if len(self.cours) < 2:
            p.setPen(QColor(150, 150, 150))
            p.drawText(self.rect(), Qt.AlignCenter, "Historique en cours de collecte...")
            return

        valeurs = self.cours + [r[0] for r in self.reperes]
        bas, haut = min(valeurs), max(valeurs)
        marge = max((haut - bas) * 0.1, 1)
        bas, haut = bas - marge, haut + marge
        gauche, droite, h, w = 48, 8, self.height() - 12, self.width()

        def y(v):
            return 6 + (haut - v) / (haut - bas) * (h - 6)

        def x(i):
            return gauche + i * (w - gauche - droite) / (len(self.cours) - 1)

        p.setPen(QPen(QColor(60, 66, 80), 1))
        for k in range(5):
            v = bas + (haut - bas) * k / 4
            p.drawLine(gauche, int(y(v)), w - droite, int(y(v)))
            p.setPen(QColor(150, 155, 170))
            p.drawText(2, int(y(v)) + 4, f"{v:.0f}")
            p.setPen(QPen(QColor(60, 66, 80), 1))

        for prix, libelle, couleur in self.reperes:
            p.setPen(QPen(QColor(couleur), 1, Qt.DashLine))
            p.drawLine(gauche, int(y(prix)), w - droite, int(y(prix)))
            p.drawText(gauche + 4, int(y(prix)) - 2, libelle)

        hausse = self.cours[-1] >= self.cours[0]
        p.setPen(QPen(QColor(60, 200, 110) if hausse else QColor(235, 80, 80), 2))
        for i in range(1, len(self.cours)):
            p.drawLine(int(x(i - 1)), int(y(self.cours[i - 1])), int(x(i)), int(y(self.cours[i])))
        p.setPen(QColor(255, 255, 255))
        p.drawText(w - 70, 16, f"{self.cours[-1]}")


def _table(colonnes, hauteur):
    table = QTableWidget(0, len(colonnes))
    table.setHorizontalHeaderLabels(colonnes)
    table.setEditTriggers(QAbstractItemView.NoEditTriggers)
    table.setSelectionBehavior(QAbstractItemView.SelectRows)
    table.setSelectionMode(QAbstractItemView.SingleSelection)
    table.horizontalHeader().setSectionResizeMode(QHeaderView.Stretch)
    table.setMaximumHeight(hauteur)
    return table


def _bouton(texte, action):
    bouton = QPushButton(texte)
    bouton.setAutoDefault(False)
    bouton.clicked.connect(lambda _=False: action())
    return bouton


def _couleur(case, texte):
    if texte[:1] == "+" and not texte.startswith("+0"):
        case.setForeground(QColor(40, 160, 80))
    elif texte[:1] == "-" and texte[1:2].isdigit():
        case.setForeground(QColor(220, 60, 60))


class BourseOnglet(QWidget):
    """Mini Wall Street : cours, courbe, puis trois sous-onglets
    (Ordres, Carnet entre joueurs, Options)."""

    GENRES = [
        ("Limite d'achat (cours ≤ prix)", "achat", "limite"),
        ("Stop d'achat (cours ≥ prix)", "achat", "stop"),
        ("Limite de vente (cours ≥ prix)", "vente", "limite"),
        ("Stop de vente / stop loss (cours ≤ prix)", "vente", "stop"),
    ]
    ECHEANCES = [5, 15, 60]

    ordres = []
    ordres_carnet = []
    options = []
    carnet = {}

    def __init__(self, send, parent=None):
        super().__init__(parent)
        self.send = send
        self.titres = []
        page = QVBoxLayout(self)

        self.resume = QLabel("")
        page.addWidget(self.resume)

        self.table = _table(
            ["Titre", "Cours", "Variation", "Position", "Prix moyen", "Gain/perte", "Dividende"], 150)
        self.table.itemSelectionChanged.connect(self.selection_changee)
        page.addWidget(self.table)

        self.graphique = Graphique()
        page.addWidget(self.graphique, 1)

        self.sous_onglets = QTabWidget()
        self.sous_onglets.addTab(self._page_ordres(), "Ordres")
        self.sous_onglets.addTab(self._page_carnet(), "Carnet entre joueurs")
        self.sous_onglets.addTab(self._page_options(), "Options")
        page.addWidget(self.sous_onglets)

        self.message = QLabel("Sélectionnez un titre.")
        page.addWidget(self.message)

        # Rafraîchit les cours tant que l'onglet est affiché.
        self.minuteur = QTimer(self)
        self.minuteur.timeout.connect(lambda: self.isVisible() and self.actualiser())
        self.minuteur.start(5_000)

    # ----- construction des sous-onglets --------------------------------

    def _page_ordres(self):
        page = QWidget()
        mise = QVBoxLayout(page)

        ligne = QHBoxLayout()
        ligne.addWidget(QLabel("Quantité"))
        self.quantite = QSpinBox()
        self.quantite.setRange(1, 1_000_000)
        ligne.addWidget(self.quantite)
        ligne.addWidget(QLabel("Levier"))
        self.levier = QComboBox()
        for x in (1, 2, 3):
            self.levier.addItem(f"x{x}", x)
        ligne.addWidget(self.levier)
        for texte, action in (
            ("Acheter", "bourse_buy"), ("Vendre", "bourse_sell"),
            ("Vendre à découvert", "bourse_short"), ("Racheter", "bourse_cover"),
        ):
            ligne.addWidget(_bouton(texte, lambda a=action: self.echanger(a)))
        mise.addLayout(ligne)

        ordre = QHBoxLayout()
        self.genre = QComboBox()
        for texte, _, _ in self.GENRES:
            self.genre.addItem(texte)
        self.prix = QSpinBox()
        self.prix.setRange(1, 10_000)
        self.prix.setValue(100)
        ordre.addWidget(QLabel("Ordre"))
        ordre.addWidget(self.genre, 1)
        ordre.addWidget(QLabel("Prix"))
        ordre.addWidget(self.prix)
        ordre.addWidget(_bouton("Placer l'ordre", self.placer_ordre))
        mise.addLayout(ordre)

        self.table_ordres = _table(["Titre", "Sens", "Type", "Prix", "Quantité"], 70)
        mise.addWidget(self.table_ordres)
        mise.addWidget(_bouton("Annuler l'ordre sélectionné", self.annuler_ordre))
        return page

    def _page_carnet(self):
        page = QWidget()
        mise = QVBoxLayout(page)
        mise.addWidget(QLabel(
            "Ordres des autres joueurs pour le titre sélectionné. Un ordre qui croise le "
            "carnet s'exécute au prix de l'ordre en attente."))

        cotes = QHBoxLayout()
        self.table_achats = _table(["Demande (achat) : prix", "Quantité"], 130)
        self.table_ventes = _table(["Offre (vente) : prix", "Quantité"], 130)
        cotes.addWidget(self.table_achats)
        cotes.addWidget(self.table_ventes)
        mise.addLayout(cotes)

        ligne = QHBoxLayout()
        ligne.addWidget(QLabel("Prix"))
        self.prix_carnet = QSpinBox()
        self.prix_carnet.setRange(1, 10_000)
        self.prix_carnet.setValue(100)
        ligne.addWidget(self.prix_carnet)
        ligne.addWidget(QLabel("Quantité"))
        self.quantite_carnet = QSpinBox()
        self.quantite_carnet.setRange(1, 1_000_000)
        ligne.addWidget(self.quantite_carnet)
        ligne.addWidget(_bouton("Acheter au carnet", lambda: self.ordre_carnet("achat")))
        ligne.addWidget(_bouton("Vendre au carnet", lambda: self.ordre_carnet("vente")))
        mise.addLayout(ligne)

        self.table_mes_ordres = _table(["Titre", "Sens", "Prix", "Quantité restante"], 70)
        mise.addWidget(self.table_mes_ordres)
        mise.addWidget(_bouton("Retirer l'ordre sélectionné du carnet", self.retirer_ordre_carnet))
        return page

    def _page_options(self):
        page = QWidget()
        mise = QVBoxLayout(page)
        mise.addWidget(QLabel(
            "1 option = 1 action. Call : gagne si le cours monte au-dessus du strike. "
            "Put : gagne s'il descend en dessous. Réglé en argent à l'échéance."))

        ligne = QHBoxLayout()
        self.genre_option = QComboBox()
        self.genre_option.addItem("Call (hausse)", "call")
        self.genre_option.addItem("Put (baisse)", "put")
        self.strike = QSpinBox()
        self.strike.setRange(1, 20_000)
        self.strike.setValue(100)
        self.echeance = QComboBox()
        for m in self.ECHEANCES:
            self.echeance.addItem(f"{m} min", m)
        self.quantite_option = QSpinBox()
        self.quantite_option.setRange(1, 1_000_000)
        for libelle, widget in (
            ("Type", self.genre_option), ("Strike", self.strike),
            ("Échéance", self.echeance), ("Quantité", self.quantite_option),
        ):
            ligne.addWidget(QLabel(libelle))
            ligne.addWidget(widget)
        mise.addLayout(ligne)

        boutons = QHBoxLayout()
        boutons.addWidget(_bouton("Demander la prime", lambda: self.option("bourse_option_quote")))
        boutons.addWidget(_bouton("Acheter", lambda: self.option("bourse_option_buy")))
        mise.addLayout(boutons)

        self.table_options = _table(
            ["Titre", "Type", "Strike", "Reste", "Quantité", "Prime payée", "Valeur actuelle"], 90)
        mise.addWidget(self.table_options)
        mise.addWidget(_bouton("Revendre l'option sélectionnée", self.revendre_option))
        return page

    def _page_salon(self):
        page = QWidget()
        mise = QVBoxLayout(page)

        self.lbl_conseil = QLabel("")
        self.lbl_conseil.setWordWrap(True)
        self.lbl_conseil.setStyleSheet("padding:6px;border:1px solid #888;")
        mise.addWidget(QLabel("Conseil du moment (le plus rentable) :"))
        mise.addWidget(self.lbl_conseil)
        self.lbl_autres = QLabel("")
        self.lbl_autres.setWordWrap(True)
        mise.addWidget(self.lbl_autres)

        boutons = QHBoxLayout()
        self.btn_executer = _bouton("Exécuter le conseil", self.executer_conseil)
        boutons.addWidget(self.btn_executer)
        boutons.addWidget(_bouton("Demander au conseiller", lambda: self.parler("Quel est ton conseil ?")))
        mise.addLayout(boutons)

        self.journal = QTextEdit()
        self.journal.setReadOnly(True)
        mise.addWidget(self.journal, 1)

        saisie = QHBoxLayout()
        self.champ = QLineEdit()
        self.champ.setPlaceholderText("Écrire à votre ami... (« conseil » appelle le conseiller)")
        self.champ.returnPressed.connect(self.envoyer_message)
        saisie.addWidget(self.champ, 1)
        saisie.addWidget(_bouton("Envoyer", self.envoyer_message))
        mise.addLayout(saisie)
        return page

    conseil = None
    salon = None
    dernier_message = None

    def parler(self, texte):
        self.send({"action": "bourse_chat_send", "texte": texte})

    def envoyer_message(self):
        texte = self.champ.text().strip()
        if texte:
            self.champ.clear()
            self.parler(texte)

    def executer_conseil(self):
        if self.conseil and self.conseil.get("executable"):
            self.send({"action": "bourse_advisor_do", "kind": self.conseil["kind"], "titre": self.conseil["titre"]})

    def _maj_salon(self, chat):
        if self.salon is None:
            self.salon = self._page_salon()
            self.sous_onglets.addTab(self.salon, "Salon et conseiller")
        self.conseil = chat["conseil"]
        c = self.conseil
        urgence = "URGENT - " if c["urgent"] else ""
        gain = f"\nGain estimé : {c['gain']:+.0f}    Risque : {c['risque']}" if c["kind"] != "aucune" else ""
        self.lbl_conseil.setText(f"{urgence}{c['texte']}{gain}")
        self.btn_executer.setEnabled(bool(c["executable"]))
        autres = chat.get("autres", [])
        self.lbl_autres.setText("Autres : " + " | ".join(a["texte"] for a in autres[:2]) if autres else "")

        messages = chat["messages"]
        signature = (len(messages), messages[-1]["at"] if messages else 0, messages[-1]["texte"] if messages else "")
        if signature != self.dernier_message:
            self.dernier_message = signature
            lignes = []
            for m in messages:
                heure = time.strftime("%H:%M", time.localtime(m["at"]))
                texte = m["texte"].replace("&", "&amp;").replace("<", "&lt;").replace("\n", "<br>")
                nom = f"<b style='color:#2a7'>{m['nom']}</b>" if m["nom"] == "Conseiller" else f"<b>{m['nom']}</b>"
                lignes.append(f"<span style='color:#888'>{heure}</span> {nom} : {texte}")
            self.journal.setHtml("<br>".join(lignes))
            barre = self.journal.verticalScrollBar()
            barre.setValue(barre.maximum())

    # ----- envoi -------------------------------------------------------

    def titre_choisi(self):
        ligne = self.table.currentRow()
        if ligne < 0:
            self.message.setText("Sélectionnez un titre.")
            return None
        return self.table.item(ligne, 0).text()

    def actualiser(self):
        self.send({"action": "bourse_info"})

    def echanger(self, action):
        titre = self.titre_choisi()
        if titre:
            demande = {"action": action, "titre": titre, "quantite": self.quantite.value()}
            if action == "bourse_buy":
                demande["levier"] = self.levier.currentData()
            self.send(demande)

    def placer_ordre(self):
        titre = self.titre_choisi()
        if titre:
            _, sens, genre = self.GENRES[self.genre.currentIndex()]
            self.send({
                "action": "bourse_order", "titre": titre, "sens": sens, "genre": genre,
                "prix": self.prix.value(), "quantite": self.quantite.value(),
            })

    def annuler_ordre(self):
        ligne = self.table_ordres.currentRow()
        if ligne >= 0:
            self.send({"action": "bourse_cancel", "id": self.ordres[ligne]["id"]})

    def ordre_carnet(self, sens):
        titre = self.titre_choisi()
        if titre:
            self.send({
                "action": "bourse_book_order", "titre": titre, "sens": sens,
                "prix": self.prix_carnet.value(), "quantite": self.quantite_carnet.value(),
            })

    def retirer_ordre_carnet(self):
        ligne = self.table_mes_ordres.currentRow()
        if ligne >= 0:
            self.send({"action": "bourse_book_cancel", "id": self.ordres_carnet[ligne]["id"]})

    def option(self, action):
        titre = self.titre_choisi()
        if titre:
            self.send({
                "action": action, "titre": titre, "genre": self.genre_option.currentData(),
                "strike": self.strike.value(), "minutes": self.echeance.currentData(),
                "quantite": self.quantite_option.value(),
            })

    def revendre_option(self):
        ligne = self.table_options.currentRow()
        if ligne >= 0:
            self.send({"action": "bourse_option_sell", "id": self.options[ligne]["id"]})

    # ----- réception ---------------------------------------------------

    def recevoir(self, data):
        if data.get("message"):
            self.message.setText(data["message"])
        if not data.get("ok") or "titres" not in data:
            return

        selection = self.table.currentRow()
        self.titres = data["titres"]
        self.ordres = data.get("ordres", [])
        self.ordres_carnet = data.get("ordres_carnet", [])
        self.options = data.get("options", [])
        self.carnet = data.get("carnet", {})

        self.table.blockSignals(True)
        self.table.setRowCount(len(self.titres))
        for i, t in enumerate(self.titres):
            ecart = (t["cours"] - t["ancien"]) / t["ancien"] * 100 if t["ancien"] else 0
            q = t["quantite"]
            position = "-" if q == 0 else (f"{q} (long)" if q > 0 else f"{-q} (découvert)")
            if t["dividende_bp"]:
                reste = t["prochain_div"]
                dividende = (f"{t['dividende_bp'] / 100:.2f} % / {t['div_intervalle'] // 60} min "
                             f"(dans {reste // 60}:{reste % 60:02d})")
            else:
                dividende = "aucun"
            valeurs = (
                t["titre"], t["cours"], f"{ecart:+.1f} %", position,
                t["prix_moyen"] if q else "-", f"{t['pnl']:+d}" if q else "-", dividende,
            )
            for j, v in enumerate(valeurs):
                case = QTableWidgetItem(str(v))
                if j in (2, 5):
                    _couleur(case, str(v))
                self.table.setItem(i, j, case)
        if 0 <= selection < len(self.titres):
            self.table.selectRow(selection)
        self.table.blockSignals(False)

        self.table_ordres.setRowCount(len(self.ordres))
        for i, o in enumerate(self.ordres):
            for j, v in enumerate((o["titre"], o["sens"], o["genre"], o["prix"], o["quantite"])):
                self.table_ordres.setItem(i, j, QTableWidgetItem(str(v)))

        self.table_mes_ordres.setRowCount(len(self.ordres_carnet))
        for i, o in enumerate(self.ordres_carnet):
            for j, v in enumerate((o["titre"], o["sens"], o["prix"], o["quantite"])):
                self.table_mes_ordres.setItem(i, j, QTableWidgetItem(str(v)))

        self.table_options.setRowCount(len(self.options))
        for i, o in enumerate(self.options):
            reste = f"{o['reste_secs'] // 60} min {o['reste_secs'] % 60:02d} s"
            valeurs = (o["titre"], o["genre"], o["strike"], reste, o["quantite"], o["prime"], o["valeur"])
            for j, v in enumerate(valeurs):
                self.table_options.setItem(i, j, QTableWidgetItem(str(v)))

        balance = data.get("balance", 0)
        valeur = data.get("valeur_portefeuille", 0)
        self.resume.setText(
            f"Argent : {balance}    Portefeuille net : {valeur}    "
            f"Patrimoine : {balance + valeur}    Dette de levier : {data.get('dette_levier', 0)}    "
            f"Gains réalisés : {data.get('realise', 0):+d}    (frais 0,1 %)"
        )
        if data.get("chat_autorise") and data.get("chat"):
            self._maj_salon(data["chat"])
        self.selection_changee()

    def selection_changee(self):
        ligne = self.table.currentRow()
        if not (0 <= ligne < len(self.titres)):
            self.graphique.definir([], [])
            self._remplir_carnet(None)
            return
        t = self.titres[ligne]
        reperes = []
        if t["quantite"]:
            reperes.append((t["prix_moyen"], "prix moyen", "#e0c040"))
        for o in self.ordres:
            if o["titre"] == t["titre"]:
                reperes.append((o["prix"], f"{o['genre']} {o['sens']}", "#60a0ff"))
        self.graphique.definir(t["historique"], reperes)
        self._remplir_carnet(t["titre"])

    def _remplir_carnet(self, titre):
        niveaux = self.carnet.get(titre, {"achats": [], "ventes": []}) if titre else {"achats": [], "ventes": []}
        for table, lignes in ((self.table_achats, niveaux["achats"]), (self.table_ventes, niveaux["ventes"])):
            table.setRowCount(len(lignes))
            for i, (prix, quantite) in enumerate(lignes):
                table.setItem(i, 0, QTableWidgetItem(str(prix)))
                table.setItem(i, 1, QTableWidgetItem(str(quantite)))
