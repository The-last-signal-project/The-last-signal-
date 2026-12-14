"""Onglets « Banque » et « Wall Street » de la fenêtre du marché."""

from PySide6.QtCore import Qt, QTimer
from PySide6.QtWidgets import (
    QAbstractItemView, QHBoxLayout, QHeaderView, QLabel, QPushButton,
    QSpinBox, QTableWidget, QTableWidgetItem, QVBoxLayout, QWidget,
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
        page.addStretch(1)

    def envoyer(self, action):
        self.send({"action": action, "montant": self.montant.value()})

    def actualiser(self):
        self.send({"action": "bank_info"})

    def recevoir(self, data):
        self.message.setText(data.get("message", ""))
        if data.get("ok"):
            self.lbl_solde.setText(f"Dette : {data['dette']}    Investi : {data['investi']}")


class BourseOnglet(QWidget):
    """Mini Wall Street : F corp, C corp et M corp."""

    def __init__(self, send, parent=None):
        super().__init__(parent)
        self.send = send
        page = QVBoxLayout(self)

        self.table = QTableWidget(0, 4)
        self.table.setHorizontalHeaderLabels(["Titre", "Cours", "Variation", "Mes actions"])
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.SingleSelection)
        self.table.horizontalHeader().setSectionResizeMode(QHeaderView.Stretch)

        self.quantite = QSpinBox()
        self.quantite.setRange(1, 1_000_000)
        self.message = QLabel("Sélectionnez un titre.")

        page.addWidget(QLabel("Les cours bougent toutes les minutes (±5 %)."))
        page.addWidget(self.table, 1)

        ligne = QHBoxLayout()
        ligne.addWidget(QLabel("Quantité"))
        ligne.addWidget(self.quantite)
        for texte, action in (("Acheter", "bourse_buy"), ("Vendre", "bourse_sell")):
            bouton = QPushButton(texte)
            bouton.setAutoDefault(False)
            bouton.clicked.connect(lambda _=False, a=action: self.echanger(a))
            ligne.addWidget(bouton)
        page.addLayout(ligne)
        page.addWidget(self.message)

        # Rafraîchit les cours tant que l'onglet est affiché.
        self.minuteur = QTimer(self)
        self.minuteur.timeout.connect(lambda: self.isVisible() and self.actualiser())
        self.minuteur.start(10_000)

    def actualiser(self):
        self.send({"action": "bourse_info"})

    def echanger(self, action):
        ligne = self.table.currentRow()
        if ligne < 0:
            self.message.setText("Sélectionnez un titre.")
            return
        self.send({
            "action": action,
            "titre": self.table.item(ligne, 0).text(),
            "quantite": self.quantite.value(),
        })

    def recevoir(self, data):
        if data.get("message"):
            self.message.setText(data["message"])
        if not data.get("ok"):
            return
        titres = data.get("titres", [])
        self.table.setRowCount(len(titres))
        for i, t in enumerate(titres):
            ecart = t["cours"] - t["ancien"]
            for j, valeur in enumerate((t["titre"], t["cours"], f"{ecart:+d}", t["quantite"])):
                case = QTableWidgetItem(str(valeur))
                if j == 2 and ecart:
                    case.setForeground(Qt.darkGreen if ecart > 0 else Qt.red)
                self.table.setItem(i, j, case)
