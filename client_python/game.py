from __future__ import annotations

import json
import queue
import struct
import threading
import uuid

from PySide6.QtCore import QPointF, QRectF, Qt, QTimer
from PySide6.QtGui import QBrush, QColor, QKeyEvent, QPainter, QPen
from PySide6.QtWidgets import (
    QApplication, QFrame, QLabel, QMainWindow, QPushButton, QVBoxLayout,
)

from .client import Client
from .combat_client import COOLDOWN_S, NOMS_ARMES, RAYON_CURSEUR, CombatClient
from .market_window import MarketDialog
from .upgrade_window import UpgradeDialog
from .equip_window import EquipDialog
from .fuse_window import FuseDialog
from .packet import Packet, PacketType
from .packets.move import MovePacket


class Game(QMainWindow):
    """
    Prototype 2D jouable de The Last Signal.

    Le client 2D est une étape intermédiaire avant la transition
    progressive vers le client 3D.

    Réseau :

        MOVE
            x : i32
            y : i32
            z : i32

        PLAYER_STATE
            player_id : UUID (16 octets)
            x         : i32
            y         : i32
            z         : i32

        PLAYER_REMOVE
            player_id : UUID (16 octets)

    Architecture :

        Thread réseau
              |
              v
        network_queue
              |
              v
        Thread Qt / QTimer
              |
              v
        état du jeu
              |
              v
        rendu Qt
    """

    # =============================================================
    # CONFIGURATION
    # =============================================================

    PLAYER_SIZE = 30
    # Pixels par image (16 ms) pour 1 point de vitesse : 10 de vitesse = 5 px.
    PIXELS_PAR_VITESSE = 0.5
    reste_deplacement = 0.0

    WORLD_WIDTH = 1000
    WORLD_HEIGHT = 700

    # --- Zone du trésor (géométrie identique au serveur) ------
    KEY_SIZE = 20
    TREASURE_SIZE = 30

    GAME_TIMER_INTERVAL = 16
    NETWORK_TIMER_INTERVAL = 16

    # =============================================================
    # INITIALISATION
    # =============================================================

    def __init__(self, client: Client) -> None:
        super().__init__()

        self.client = client

        self.setWindowTitle(
            "The Last Signal - Prototype 2D"
        )

        self.setFixedSize(
            self.WORLD_WIDTH,
            self.WORLD_HEIGHT,
        )

        # =========================================================
        # ÉTAT DU JOUEUR LOCAL
        # =========================================================

        self.player_x = 100
        self.player_y = 100
        self.player_z = 0

        # =========================================================
        # JOUEURS DISTANTS
        #
        # UUID -> (x, y, z)
        # =========================================================

        self.remote_players: dict[
            uuid.UUID,
            tuple[int, int, int],
        ] = {}

        # =========================================================
        # FILE RÉSEAU
        #
        # Le thread réseau ne modifie jamais directement l'état
        # graphique Qt.
        #
        # Il place uniquement les paquets dans cette file.
        # =========================================================

        self.network_queue: queue.Queue = queue.Queue()

        # =========================================================
        # ÉTAT DES TOUCHES
        # =========================================================

        self.keys: set[int] = set()

        self.setFocusPolicy(
            Qt.StrongFocus
        )

        self.setFocus()

        # Curseur en croix, suivi de la souris même sans clic (visée).
        self.setCursor(Qt.CursorShape.CrossCursor)
        self.setMouseTracking(True)

        # Combat : arme choisie (touche C), clic pour attaquer, monstres.
        self.combat = CombatClient()

        # =========================================================
        # MURS
        # =========================================================

        self.walls = [
            # Mur du haut, interrompu par la porte (x 470 -> 530)
            QRectF(250, 150, 220, 30),
            QRectF(530, 150, 220, 30),
            QRectF(
                250,
                520,
                500,
                30,
            ),
            QRectF(
                250,
                180,
                30,
                340,
            ),
            QRectF(
                720,
                180,
                30,
                340,
            ),
        ]

        # =========================================================
        # ÉTAT DU JEU
        # =========================================================

        # =========================================================
        # TRÉSOR, CLÉ ET PORTE
        # =========================================================

        # Porte dans le mur du haut : bloquante sauf pour le porteur de la clé
        self.door = QRectF(470, 150, 60, 30)

        # Trésor au centre de l'enceinte (500, 350)
        self.treasure = QRectF(485, 335, 30, 30)

        # État de la clé et du trésor : décidé par le serveur (ZONE_STATE)
        self.key_pos: tuple[int, int] | None = None   # clé au sol
        self.key_holder: uuid.UUID | None = None
        self.treasure_taker: uuid.UUID | None = None
        self.treasure_level = 0   # niveau du trésor (1 à 5)

        # Inventaire (touche I) : réponse du serveur, ou None tant qu'elle n'est pas arrivée
        self.inventory_open = False
        self.inventory_data: dict | None = None

        # Stats du personnage (HUD en haut a gauche), envoyees par le serveur
        self.stats_data: dict | None = None
        # Les stats ne sont plus relues en boucle : une première demande au
        # démarrage, puis seulement après une action qui peut les modifier
        # (voir ACTIONS_QUI_CHANGENT_LES_STATS).
        QTimer.singleShot(500, self.request_stats)
        self.inventory_scroll = 0

        # Inventaire : liste simple par défaut, détails via le bouton
        self.inventory_details = False
        self.inventory_details_rect = QRectF()

        # Stats complètes (touche P) : le HUD ne montre que vie / mana / faim
        self.stats_open = False

        # Marché (touche S) : fenêtre ouverte, ou None
        self.market_dialog: MarketDialog | None = None

        # Amélioration des objets (touche U) : fenêtre ouverte, ou None
        self.upgrade_dialog: UpgradeDialog | None = None

        # Équipement des objets (touche E) : fenêtre ouverte, ou None
        self.equip_dialog: EquipDialog | None = None

        # Fusion d'objets (touche F) : fenêtre ouverte, ou None
        self.fuse_dialog: FuseDialog | None = None

        self.message = ""
        self.message_frames = 0

        self.running = True

        # =========================================================
        # THREAD RÉSEAU
        # =========================================================

        self.network_thread = threading.Thread(
            target=self.network_loop,
            name="GameNetworkThread",
            daemon=True,
        )

        self.network_thread.start()

        # =========================================================
        # TIMER RÉSEAU
        #
        # Le thread Qt récupère les paquets depuis la queue.
        #
        # Cela garantit que les modifications de l'état du jeu
        # restent dans le thread Qt.
        # =========================================================

        self.network_timer = QTimer(self)

        self.network_timer.timeout.connect(
            self.process_network_queue
        )

        self.network_timer.start(
            self.NETWORK_TIMER_INTERVAL
        )

        # =========================================================
        # TIMER DE JEU
        # =========================================================

        self.game_timer = QTimer(self)

        self.game_timer.timeout.connect(
            self.update_game
        )

        self.game_timer.start(
            self.GAME_TIMER_INTERVAL
        )

    # =============================================================
    # RÉSEAU
    # =============================================================

    # ----- mort ----------------------------------------------------

    mort = False
    ecran_mort = None

    def maj_mort(self) -> None:
        """Affiche ou masque l'écran de mort selon les PV."""

        d = self.stats_data
        mort = d is not None and d.get("hp", 1) <= 0

        if mort == self.mort:
            return

        self.mort = mort

        if self.ecran_mort is None:
            cadre = QFrame(self)
            cadre.setGeometry(0, 0, self.WORLD_WIDTH, self.WORLD_HEIGHT)
            cadre.setStyleSheet(
                "QFrame{background:rgba(60,0,0,210);}"
                "QLabel{background:transparent;color:white;font-size:40px;}"
                "QPushButton{background:#333;color:white;font-size:18px;padding:10px;}"
            )
            boite = QVBoxLayout(cadre)
            boite.setAlignment(Qt.AlignmentFlag.AlignCenter)
            boite.addWidget(QLabel("Vous êtes mort(e)"), alignment=Qt.AlignmentFlag.AlignCenter)

            for texte, action in (("Ressusciter", self.ressusciter),):
                bouton = QPushButton(texte)
                bouton.setFixedWidth(240)
                bouton.setFocusPolicy(Qt.FocusPolicy.NoFocus)
                bouton.clicked.connect(action)
                boite.addWidget(bouton, alignment=Qt.AlignmentFlag.AlignCenter)

            self.ecran_mort = cadre

        self.keys.clear()
        self.combat.annuler_charge()
        self.ecran_mort.setVisible(mort)
        self.ecran_mort.raise_()

    def ressusciter(self) -> None:
        self.send_combat_request({"action": "respawn"})

    def draw_xp_bar(self, painter: QPainter) -> None:
        d = self.stats_data

        if d is None:
            return

        self._draw_bar(
            painter, 300, self.WORLD_HEIGHT - 24, 400, f"Niv {d['niv']}  XP",
            d.get("xp", 0), d.get("xp_suivant", 100), QColor(130, 80, 200),
        )

    def network_loop(self) -> None:
        """
        Attend les paquets envoyés par le serveur.

        IMPORTANT :

        Ce thread ne modifie pas directement l'état du jeu Qt.

        Il place simplement les paquets reçus dans network_queue.
        """

        print(
            "[GAME] Thread réseau démarré."
        )

        while self.running:

            if not self.client.connected:
                break

            try:
                packet = self.client.receive_packet()

            except Exception as exc:
                print(
                    "[GAME] Erreur réception réseau :",
                    repr(exc),
                )

                break

            if packet is None:
                continue

            try:
                self.network_queue.put_nowait(
                    packet
                )

            except queue.Full:
                print(
                    "[GAME] File réseau pleine."
                )

        print(
            "[GAME] Thread réseau arrêté."
        )

    # =============================================================
    # TRAITEMENT FILE RÉSEAU
    # =============================================================

    def process_network_queue(self) -> None:
        """
        Traite les paquets reçus par le thread réseau.

        Cette méthode est appelée par QTimer et s'exécute donc
        dans le thread Qt principal.

        Les modifications de l'état du jeu et les appels à update()
        restent ainsi dans le thread graphique.
        """

        processed = 0

        while processed < 100:

            try:
                packet = self.network_queue.get_nowait()

            except queue.Empty:
                break

            try:
                self.handle_packet(packet)

            except Exception as exc:
                print(
                    "[GAME] Erreur traitement paquet :",
                    repr(exc),
                )

            processed += 1

    # =============================================================
    # TRAITEMENT PAQUETS
    # =============================================================

    def handle_packet(self, packet) -> None:
        """
        Traite un paquet reçu du serveur.

        Cette méthode doit être exécutée uniquement dans le thread
        Qt principal.
        """

        packet_type = packet.packet_type

        # ---------------------------------------------------------
        # ZONE_STATE : clé / trésor (autorité serveur)
        # ---------------------------------------------------------

        if packet_type == PacketType.ZONE_STATE:

            self.handle_zone_state(packet)

            return

        # ---------------------------------------------------------
        # TREASURE_REWARD : contenu du coffre gagné (JSON)
        # ---------------------------------------------------------

        if packet_type == PacketType.TREASURE_REWARD:

            self.handle_treasure_reward(packet.payload)

            return

        # ---------------------------------------------------------
        # INVENTORY_RESPONSE : inventaire + argent (JSON)
        # ---------------------------------------------------------

        if packet_type == PacketType.INVENTORY_RESPONSE:

            self.handle_inventory(packet.payload)

            return

        # ---------------------------------------------------------
        # STATS_RESPONSE : stats du personnage (JSON)
        # ---------------------------------------------------------

        if packet_type == PacketType.STATS_RESPONSE:

            self.handle_stats(packet.payload)

            return

        # ---------------------------------------------------------
        # MARKET_RESPONSE : réponse du marché (JSON)
        # ---------------------------------------------------------

        if packet_type == PacketType.MARKET_RESPONSE:

            self.handle_market_response(packet.payload)

            return

        # ---------------------------------------------------------
        # UPGRADE_RESPONSE : réponse de l'amélioration (JSON)
        # ---------------------------------------------------------

        if packet_type == PacketType.UPGRADE_RESPONSE:

            self.handle_upgrade_response(packet.payload)

            return

        # ---------------------------------------------------------
        # EQUIP_RESPONSE : réponse de l'équipement (JSON)
        # ---------------------------------------------------------

        if packet_type == PacketType.EQUIP_RESPONSE:

            self.handle_equip_response(packet.payload)

            return

        # ---------------------------------------------------------
        # FUSE_RESPONSE : réponse de la fusion (JSON)
        # ---------------------------------------------------------

        if packet_type == PacketType.FUSE_RESPONSE:

            self.handle_fuse_response(packet.payload)

            return

        # ---------------------------------------------------------
        # COMBAT : monstres, réponse à mon attaque, événements
        # ---------------------------------------------------------

        if packet_type == PacketType.MONSTERS_STATE:

            self.combat.maj_monstres(self.decode_json(packet.payload))
            self.update()

            return

        if packet_type == PacketType.COMBAT_RESPONSE:

            reponse = self.decode_json(packet.payload)

            if reponse.get("action") == "respawn":
                self.request_stats()

            elif self.combat.gerer_reponse(reponse):
                self.request_stats()  # mana, XP, niveau, dégâts...

            self.update()

            return

        if packet_type == PacketType.COMBAT_EVENT:

            session = self.get_local_player_id()

            if self.combat.gerer_evenement(
                self.decode_json(packet.payload),
                str(session) if session is not None else None,
                (self.player_x + self.PLAYER_SIZE / 2, self.player_y),
            ):
                self.request_stats()  # mes PV ont changé

            self.update()

            return

        # ---------------------------------------------------------
        # PLAYER_STATE
        # ---------------------------------------------------------

        if packet_type == PacketType.PLAYER_STATE:

            self.handle_player_state(
                packet.payload
            )

            return

        # ---------------------------------------------------------
        # PLAYER_REMOVE
        # ---------------------------------------------------------

        if packet_type == PacketType.PLAYER_REMOVE:

            self.handle_player_remove(
                packet.payload
            )

            return

    # =============================================================
    # PLAYER STATE
    # =============================================================

    def handle_player_state(
        self,
        payload: bytes,
    ) -> None:
        """
        Traite un PLAYER_STATE.

        Format :

            16 octets : UUID
             4 octets : x
             4 octets : y
             4 octets : z

        Total : 28 octets.
        """

        if len(payload) != 28:

            print(
                "[GAME] PLAYER_STATE invalide : "
                f"{len(payload)} octets "
                "au lieu de 28."
            )

            return

        # ---------------------------------------------------------
        # UUID
        # ---------------------------------------------------------

        try:

            player_id = uuid.UUID(
                bytes=payload[:16]
            )

        except ValueError:

            print(
                "[GAME] UUID PLAYER_STATE invalide."
            )

            return

        # ---------------------------------------------------------
        # POSITION
        # ---------------------------------------------------------

        try:

            x, y, z = struct.unpack(
                "!iii",
                payload[16:28],
            )

        except struct.error:

            print(
                "[GAME] Position PLAYER_STATE invalide."
            )

            return

        # ---------------------------------------------------------
        # JOUEUR LOCAL
        # ---------------------------------------------------------

        local_id = self.get_local_player_id()

        if (
            local_id is not None
            and player_id == local_id
        ):

            self.player_x = x
            self.player_y = y
            self.player_z = z

            self.update()

            return

        # ---------------------------------------------------------
        # JOUEUR DISTANT
        #
        # L'identité repose exclusivement sur l'UUID.
        # ---------------------------------------------------------

        self.remote_players[player_id] = (
            x,
            y,
            z,
        )

        self.update()

    # =============================================================
    # PLAYER REMOVE
    # =============================================================

    def handle_player_remove(
        self,
        payload: bytes,
    ) -> None:
        """
        Traite un PLAYER_REMOVE.

        Format :

            16 octets : UUID
        """

        if len(payload) != 16:

            print(
                "[GAME] PLAYER_REMOVE invalide : "
                f"{len(payload)} octets "
                "au lieu de 16."
            )

            return

        try:

            player_id = uuid.UUID(
                bytes=payload
            )

        except ValueError:

            print(
                "[GAME] UUID PLAYER_REMOVE invalide."
            )

            return

        self.remote_players.pop(
            player_id,
            None,
        )

        self.update()

    # =============================================================
    # UUID LOCAL
    # =============================================================

    def get_local_player_id(
        self,
    ) -> uuid.UUID | None:
        """
        Retourne l'UUID local si Client.session_id
        est renseigné.
        """

        session_id = getattr(
            self.client,
            "session_id",
            None,
        )

        if session_id is None:
            return None

        if isinstance(
            session_id,
            uuid.UUID,
        ):
            return session_id

        try:

            return uuid.UUID(
                str(session_id)
            )

        except (
            ValueError,
            TypeError,
            AttributeError,
        ):

            return None

    # =============================================================
    # BOUCLE DE JEU
    # =============================================================

    def update_game(self) -> None:
        """
        Met à jour le joueur local.

        Le déplacement reste actuellement client-side pour le
        prototype.

        Le protocole conserve x/y/z afin de préparer la future
        transition vers le monde 3D.
        """

        old_x = self.player_x
        old_y = self.player_y
        old_z = self.player_z

        dx = 0
        dy = 0

        # La vitesse vient des stats du serveur (10 tant qu'elles manquent).
        vitesse = (self.stats_data or {}).get("vitesse", 10)
        self.reste_deplacement += vitesse * self.PIXELS_PAR_VITESSE
        pas = int(self.reste_deplacement)
        self.reste_deplacement -= pas

        if self.mort:
            self.keys.clear()

        # ---------------------------------------------------------
        # HAUT
        # ---------------------------------------------------------

        if (
            Qt.Key.Key_Z in self.keys
            or Qt.Key.Key_W in self.keys
        ):

            dy -= pas

        # ---------------------------------------------------------
        # BAS
        # ---------------------------------------------------------

        
        if Qt.Key.Key_S in self.keys:

            dy += pas

        # ---------------------------------------------------------
        # GAUCHE
        # ---------------------------------------------------------

        if (
            Qt.Key.Key_Q in self.keys
            or Qt.Key.Key_A in self.keys
        ):

            dx -= pas

        # ---------------------------------------------------------
        # DROITE
        # ---------------------------------------------------------

        if Qt.Key.Key_D in self.keys:

            dx += pas

        # ---------------------------------------------------------
        # DÉPLACEMENT
        # ---------------------------------------------------------

        if dx != 0 or dy != 0:

            # Par petits pas : un joueur rapide ne traverse pas les murs
            # et s'arrête contre eux.
            while dx or dy:
                sx, sy = max(-5, min(5, dx)), max(-5, min(5, dy))
                self.move_player(sx, sy)
                dx, dy = dx - sx, dy - sy

        # ---------------------------------------------------------
        # MESSAGE À L'ÉCRAN
        # ---------------------------------------------------------

        if self.message_frames > 0:
            self.message_frames -= 1

        # ---------------------------------------------------------
        # ENVOI AU SERVEUR
        # ---------------------------------------------------------

        if (
            self.player_x != old_x
            or self.player_y != old_y
            or self.player_z != old_z
        ):

            self.send_position_to_server()

        # ---------------------------------------------------------
        # RENDU
        # ---------------------------------------------------------

        self.update()

    # =============================================================
    # DÉPLACEMENT LOCAL
    # =============================================================

    def move_player(
        self,
        dx: int,
        dy: int,
    ) -> None:
        """
        Déplace le joueur local avec limites du monde
        et collisions avec les murs.
        """

        new_x = self.player_x + dx
        new_y = self.player_y + dy

        # ---------------------------------------------------------
        # LIMITES DU MONDE
        # ---------------------------------------------------------

        new_x = max(
            0,
            min(
                new_x,
                self.WORLD_WIDTH - self.PLAYER_SIZE,
            ),
        )

        new_y = max(
            0,
            min(
                new_y,
                self.WORLD_HEIGHT - self.PLAYER_SIZE,
            ),
        )

        player_rect = QRectF(
            new_x,
            new_y,
            self.PLAYER_SIZE,
            self.PLAYER_SIZE,
        )

        # ---------------------------------------------------------
        # COLLISIONS
        # ---------------------------------------------------------

        for wall in self.walls:

            if player_rect.intersects(wall):

                return

        # La porte reste fermée tant qu'on n'a pas la clé
        if not self.can_pass() and player_rect.intersects(self.door):

            return

        # ---------------------------------------------------------
        # VALIDATION DU DÉPLACEMENT
        # ---------------------------------------------------------

        self.player_x = new_x
        self.player_y = new_y

    # =============================================================
    # TRÉSOR, CLÉ ET PORTE
    # =============================================================

    def can_pass(self) -> bool:
        """
        Vrai si le joueur local peut franchir la porte : il porte la clé,
        ou il vient de prendre le trésor (il doit pouvoir ressortir).
        Prédiction locale : le serveur reste l'autorité.
        """

        local_id = self.get_local_player_id()

        if local_id is None:
            return False

        return (
            self.key_holder == local_id
            or self.treasure_taker == local_id
        )

    def show_message(self, text: str, seconds: float = 3.0) -> None:

        self.message = text
        self.message_frames = int(
            seconds * 1000 / self.GAME_TIMER_INTERVAL
        )

    def handle_zone_state(self, packet) -> None:
        """
        Applique un ZONE_STATE reçu du serveur (thread Qt uniquement).
        """

        local_id = self.get_local_player_id()

        previous_holder = self.key_holder
        previous_taker = self.treasure_taker

        if packet.key_state == packet.KEY_ON_GROUND:
            self.key_pos = (packet.key_x, packet.key_y)
        else:
            self.key_pos = None

        self.key_holder = packet.key_holder
        self.treasure_taker = packet.treasure_taker
        self.treasure_level = packet.treasure_level

        if local_id is not None:

            if (
                self.key_holder == local_id
                and previous_holder != local_id
            ):
                self.show_message(
                    "Clé récupérée ! La porte est ouverte."
                )

            elif (
                self.treasure_taker == local_id
                and previous_taker != local_id
            ):
                self.show_message("Trésor récupéré !", 5.0)

            elif (
                self.treasure_taker is not None
                and self.treasure_taker != local_id
                and previous_taker is None
            ):
                self.show_message(
                    "Un autre joueur a récupéré le trésor.", 4.0
                )

        self.update()

    # =============================================================
    # INVENTAIRE (touche I)
    # =============================================================

    # Lignes d'objets visibles dans le panneau (le reste défile)
    INVENTORY_VISIBLE_LINES = 20

    def toggle_inventory(self) -> None:
        """Ouvre ou ferme l'inventaire ; à l'ouverture, demande les données au serveur."""

        self.inventory_open = not self.inventory_open

        if self.inventory_open:

            self.inventory_data = None   # « Chargement... » jusqu'à la réponse
            self.inventory_scroll = 0
            self.inventory_details = False

            try:
                self.client.send_packet(
                    Packet(PacketType.INVENTORY_REQUEST)
                )
            except Exception as exc:
                print("[GAME] Erreur demande inventaire :", repr(exc))

        self.update()

    def handle_inventory(self, payload: bytes) -> None:
        """Reçoit l'inventaire et l'argent envoyés par le serveur."""

        try:
            data = json.loads(payload.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            data = {"ok": False, "message": "Réponse illisible"}

        self.inventory_data = data
        self.inventory_scroll = 0

        self.update()

    def inventory_body_lines(self) -> list[str]:
        """
        Lignes de la liste d'objets. Un livre enchanté est suivi d'une
        ligne par enchantement.
        """

        data = self.inventory_data

        if data is None:
            return ["Chargement..."]

        if not data.get("ok"):
            return [data.get("message", "Erreur")]

        items = data.get("items") or []

        if not items:
            return ["(inventaire vide)"]

        lines: list[str] = []

        # Liste simple : un objet par ligne, sans détails
        if not self.inventory_details:
            return [
                f"{item.get('nom', '?')} x{item.get('quantite', 1)}"
                for item in items
            ]

        for item in items:

            line = f"{item.get('nom', '?')} x{item.get('quantite', 1)}"

            rarete = item.get("rarete")
            rang = item.get("rang")

            if rarete:
                line += f"  [{rarete}" + (f" - {rang}" if rang else "") + "]"

            # Armes et équipements : niveau, matériau, durabilité
            if item.get("niv_objet") is not None:
                line += (
                    f"  niv {item['niv_objet']}"
                    f" {item.get('materiau') or ''}"
                    f" ({item.get('durabilite', '?')}/{item.get('durabilite_max', '?')})"
                )

            enchantements = item.get("enchantements") or []

            # Seuls les livres ont un « niveau » dans la réponse du serveur
            est_livre = "niveau" in item

            if est_livre:
                line += f"  (livre niv. {item.get('niveau', '?')})"

            lines.append(line)

            if est_livre and not enchantements:
                lines.append("      aucun enchantement")

            for enchantement in enchantements:
                lines.append(f"      - {enchantement}")

        return lines

    def toggle_inventory_details(self) -> None:
        """Passe de la liste simple à la liste détaillée (et inversement)."""

        self.inventory_details = not self.inventory_details
        self.inventory_scroll = 0

        self.update()

    def send_combat_request(self, request: dict) -> None:
        """Envoie une attaque (JSON) au serveur."""

        self.client.send_packet(
            Packet(
                PacketType.COMBAT_REQUEST,
                json.dumps(request).encode("utf-8"),
            )
        )

    def mouseMoveEvent(self, event) -> None:
        """Suit le curseur (visée)."""

        self.combat.deplacer(event.position().x(), event.position().y())

        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event) -> None:
        """Relâche le clic gauche : un arc ou une arbalète bandé tire."""

        if event.button() == Qt.MouseButton.LeftButton:

            requete = self.combat.relacher(event.position().x(), event.position().y())

            if requete is not None:
                self.send_combat_request(requete)

            event.accept()

            return

        super().mouseReleaseEvent(event)

    def focusOutEvent(self, event) -> None:
        """Une fenêtre qui prend le focus annule l'arc en train d'être bandé."""

        self.combat.annuler_charge()

        super().focusOutEvent(event)

    def mousePressEvent(self, event) -> None:
        """Clic sur le bouton « Voir les détails » de l'inventaire, ou
        attaque (clic gauche) quand l'inventaire est fermé."""

        if (
            self.inventory_open
            and event.button() == Qt.MouseButton.LeftButton
            and self.inventory_details_rect.contains(event.position())
        ):
            self.toggle_inventory_details()

            event.accept()

            return

        # Clic gauche : attaque de l'arme choisie (clic maintenu pour un arc).
        if (
            event.button() == Qt.MouseButton.LeftButton
            and not self.inventory_open
        ):

            requete = self.combat.appuyer(
                event.position().x(),
                event.position().y(),
                self.stats_data,
            )

            if requete is not None:
                self.send_combat_request(requete)

            event.accept()

            return

        super().mousePressEvent(event)

    def scroll_inventory(self, step: int) -> None:
        """Fait défiler la liste d'objets de `step` lignes (borné)."""

        max_scroll = max(
            0,
            len(self.inventory_body_lines()) - self.INVENTORY_VISIBLE_LINES,
        )

        self.inventory_scroll = min(
            max(0, self.inventory_scroll + step),
            max_scroll,
        )

        self.update()

    def wheelEvent(self, event) -> None:

        if self.inventory_open:

            self.scroll_inventory(-3 if event.angleDelta().y() > 0 else 3)

            event.accept()

            return

        super().wheelEvent(event)

    def draw_inventory(self, painter: QPainter) -> None:
        """Panneau d'inventaire : argent puis objets (avec défilement).

        Liste simple (nom et quantité) ; le bouton « Voir les détails »
        ajoute rareté, niveau, matériau, durabilité et enchantements."""

        if not self.inventory_open:
            self.inventory_details_rect = QRectF()
            return

        x, y, w, h = 620, 60, 360, 540

        painter.setBrush(QBrush(QColor(0, 0, 0, 215)))
        painter.setPen(QPen(Qt.white, 2))
        painter.drawRect(x, y, w, h)

        data = self.inventory_data

        header = ["Inventaire  (I pour fermer)", ""]

        # Bouton « Voir les détails » en haut à droite du panneau
        self.inventory_details_rect = QRectF(x + w - 156, y + 8, 144, 22)

        painter.setBrush(QBrush(QColor(60, 60, 60)))
        painter.setPen(QPen(Qt.white, 1))
        painter.drawRect(self.inventory_details_rect)
        painter.drawText(
            self.inventory_details_rect,
            Qt.AlignCenter,
            "Masquer les détails" if self.inventory_details else "Voir les détails",
        )

        if data is not None and data.get("ok"):

            balance = data.get("balance")

            header.append(
                "Argent : "
                + (str(balance) if balance is not None else "indisponible")
            )

        header.append("")

        body = self.inventory_body_lines()

        max_scroll = max(0, len(body) - self.INVENTORY_VISIBLE_LINES)
        self.inventory_scroll = min(self.inventory_scroll, max_scroll)

        start = self.inventory_scroll
        visible = body[start : start + self.INVENTORY_VISIBLE_LINES]

        painter.setPen(QPen(Qt.white))

        for index, line in enumerate(header + visible):
            painter.drawText(x + 12, y + 26 + 20 * index, line)

        if max_scroll > 0:

            shown_to = start + len(visible)

            painter.drawText(
                x + 12,
                y + h - 12,
                f"Flèches / molette : défiler   ({start + 1}-{shown_to} / {len(body)})",
            )

    # =============================================================
    # STATS DU PERSONNAGE (HUD en haut a gauche)
    # =============================================================

    # Actions réussies (par type de réponse) qui peuvent changer les stats :
    # équiper / retirer un objet, améliorer (argent ou niveau), et vendre,
    # retirer de la vente ou acheter (un objet équipé quitte l'équipement).
    ACTIONS_QUI_CHANGENT_LES_STATS = {
        "equip": {"equip", "unequip"},
        "upgrade": {"money", "level"},
        "market": {"sell", "cancel_sale", "buy"},
        "fuse": {"fuse", "rarity_up"},
    }

    @staticmethod
    def decode_json(payload: bytes) -> dict:
        """Décode une réponse JSON du serveur ; {} si elle est illisible."""

        try:
            data = json.loads(payload.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            return {}

        return data if isinstance(data, dict) else {}

    def refresh_stats_if_changed(self, source: str, data: dict) -> None:
        """Relit les stats seulement si l'action réussie les a modifiées."""

        if data.get("ok") and data.get("action") in self.ACTIONS_QUI_CHANGENT_LES_STATS[source]:
            self.request_stats()

    def request_stats(self) -> None:
        """Demande au serveur les stats du personnage (lues dans la base SQL)."""

        try:
            self.client.send_packet(Packet(PacketType.STATS_REQUEST))
        except Exception as exc:
            print("[GAME] Erreur demande stats :", repr(exc))

    def handle_stats(self, payload: bytes) -> None:

        try:
            data = json.loads(payload.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            return

        nouvelles = data if data.get("ok") else None

        # Rien n'a changé : pas de mise à jour ni de redessin.
        if nouvelles == self.stats_data:
            return

        self.stats_data = nouvelles
        self.maj_mort()

        self.update()

    def _draw_bar(
        self,
        painter: QPainter,
        x: int,
        y: int,
        w: int,
        label: str,
        value: float,
        maximum: float,
        color: QColor,
    ) -> None:

        ratio = 0.0 if maximum <= 0 else max(0.0, min(1.0, value / maximum))

        painter.setPen(QPen(Qt.white, 1))
        painter.setBrush(QBrush(QColor(40, 40, 40)))
        painter.drawRect(x, y, w, 16)

        painter.setPen(Qt.NoPen)
        painter.setBrush(QBrush(color))
        painter.drawRect(x + 1, y + 1, int((w - 2) * ratio), 14)

        painter.setPen(QPen(Qt.white))
        painter.drawText(
            x + 4, y + 13, f"{label} {value:.0f}/{maximum:.0f}"
        )

    def debug_lines(self) -> list[str]:
        """Informations de développement (panneau de la touche P)."""

        local_id = self.get_local_player_id()

        return [
            f"Joueurs distants : {len(self.remote_players)}",
            "UUID local : " + ("inconnu" if local_id is None else str(local_id)[:8]),
            f"Position : {self.player_x}, {self.player_y}, {self.player_z}",
        ]

    def stats_lines(self) -> list[str]:
        """Toutes les stats du personnage (panneau de la touche P)."""

        d = self.stats_data

        if d is None:
            return ["Chargement..."]

        lines = [
            f"FOR {d['FOR']:.0f}   DEX {d['DEX']:.0f}   CON {d['CON']:.0f}",
            f"INT {d['INT']:.0f}   SAG {d['SAG']:.0f}   CHA {d['CHA']:.0f}",
            f"DEF {d['DEF']:.0f}   Vitesse {d['vitesse']:.0f}",
            f"Armure {d.get('points_armure', 0):.0f}  (+{d.get('points_armure', 0) / 2:.1f} DEF)",
            f"Contact {d['att_contact']:.0f}   Distance {d['att_distance']:.0f}",
            f"Magie {d['att_magique']:.0f}   Feu {d['att_explosive']:.0f}",
            (
                f"Degats  contact {d.get('degats_contact', 0):.0f}   "
                f"distance {d.get('degats_distance', 0):.0f}"
            ),
            (
                f"Degats  feu {d.get('degats_feu', 0):.0f}   "
                f"magie {d.get('degats_magique', 0):.0f}"
            ),
            f"Portee {d['portee']:.0f}   Precision {d['precision']:.1f}",
            f"Crit {d['taux_critique']:.1f}%  (+{d['critique']:.0f} degats)",
            f"Res elem {d['res_elements']:.1f}   Res poison {d['res_poisons']:.1f}",
        ]

        if d.get("affixs"):
            lines.append("Affixs : " + ", ".join(
                nom if d["affixs"].count(nom) == 1 else f"{nom} x{d['affixs'].count(nom)}"
                for nom in dict.fromkeys(d["affixs"])
            ))
        if d.get("competences"):
            lines.append("[R] " + ", ".join(d["competences"]))

        return lines

    # =============================================================
    # COMBAT : monstres, effets, arme, recharge, journal
    # =============================================================

    @staticmethod
    def _couleur(rgb: tuple, alpha: int = 255) -> QColor:
        return QColor(rgb[0], rgb[1], rgb[2], max(0, min(255, alpha)))

    def draw_combat(self, painter: QPainter) -> None:
        """Dessine les monstres, la visée, les effets, l'arme et le journal."""

        combat = self.combat
        maintenant = combat.horloge()
        cx, cy = combat.curseur

        # ----- monstres : carré, niveau, barre de vie -----
        for monstre in combat.monstres:

            x, y = monstre.get("x", 0), monstre.get("y", 0)
            taille = self.PLAYER_SIZE

            painter.setPen(QPen(QColor(255, 255, 255), 1))
            painter.setBrush(QBrush(QColor(150, 30, 30)))
            painter.drawRect(QRectF(x, y, taille, taille))

            painter.drawText(
                QRectF(x, y, taille, taille),
                int(Qt.AlignmentFlag.AlignCenter),
                str(monstre.get("niv", "?")),
            )

            hp, hp_max = monstre.get("hp", 0), max(1, monstre.get("hp_max", 1))
            ratio = max(0.0, min(1.0, hp / hp_max))

            painter.setPen(Qt.NoPen)
            painter.setBrush(QBrush(QColor(40, 40, 40)))
            painter.drawRect(QRectF(x, y - 7, taille, 4))
            painter.setBrush(QBrush(self.couleur_durabilite(hp, hp_max)))
            painter.drawRect(QRectF(x, y - 7, taille * ratio, 4))

        # ----- zone de visée : les monstres dans ce rayon sont ciblés -----
        painter.setBrush(Qt.NoBrush)
        painter.setPen(QPen(QColor(255, 255, 255, 70), 1, Qt.PenStyle.DashLine))
        painter.drawEllipse(QPointF(cx, cy), RAYON_CURSEUR, RAYON_CURSEUR)

        # ----- effets : traits d'attaque et textes flottants -----
        for effet in combat.effets_actifs():

            progression = effet.progression(maintenant)

            if effet.genre == "explosion":
                painter.setPen(Qt.NoPen)
                painter.setBrush(QBrush(self._couleur(effet.couleur, int(160 * (1 - progression)))))
                painter.drawEllipse(QPointF(effet.x, effet.y), effet.x2, effet.x2)

            elif effet.genre == "trait":

                painter.setPen(QPen(self._couleur(effet.couleur, int(255 * (1 - progression))), 3))
                painter.drawLine(QPointF(effet.x, effet.y), QPointF(effet.x2, effet.y2))

            else:

                painter.setPen(QPen(self._couleur(effet.couleur, int(255 * (1 - progression)))))
                painter.drawText(
                    QPointF(effet.x - 10, effet.y - 28 * progression),
                    effet.texte,
                )

        # ----- arc en cours de bandage -----
        charge = combat.charge_ratio()

        if charge is not None:

            painter.setPen(QPen(QColor(255, 255, 255), 1))
            painter.setBrush(QBrush(QColor(40, 40, 40)))
            painter.drawRect(QRectF(cx - 30, cy + 20, 60, 7))

            painter.setPen(Qt.NoPen)
            painter.setBrush(QBrush(QColor(60, 190, 70) if charge >= 1 else QColor(230, 160, 40)))
            painter.drawRect(QRectF(cx - 29, cy + 21, 58 * charge, 5))

        self.draw_arme_hud(painter)

        # ----- journal du combat (en bas à gauche) -----
        painter.setPen(QPen(QColor(235, 235, 235)))

        lignes = combat.lignes_journal()

        for i, ligne in enumerate(lignes):
            painter.drawText(
                10,
                self.WORLD_HEIGHT - 12 - 16 * (len(lignes) - 1 - i),
                ligne,
            )

    def draw_arme_hud(self, painter: QPainter) -> None:
        """Arme choisie (touche C) et recharge, en bas au centre."""

        combat = self.combat
        objet = combat.arme_courante(self.stats_data)

        x, w = 350, 300
        y = self.WORLD_HEIGHT - 82

        painter.setPen(QPen(Qt.white, 1))
        painter.setBrush(QBrush(QColor(0, 0, 0, 190)))
        painter.drawRect(QRectF(x, y, w, 50))

        if objet is None:
            titre = "[C] Mains nues  (aucune arme équipée)"
        else:
            titre = f"[C] {NOMS_ARMES[combat.arme]} : {objet.get('nom', '?')}"

        painter.drawText(QPointF(x + 8, y + 18), titre)

        reste = combat.cooldown_restant()

        painter.setPen(QPen(Qt.white, 1))
        painter.setBrush(QBrush(QColor(40, 40, 40)))
        painter.drawRect(QRectF(x + 8, y + 26, w - 16, 16))

        painter.setPen(Qt.NoPen)
        painter.setBrush(QBrush(QColor(60, 190, 70) if reste <= 0 else QColor(200, 130, 40)))
        painter.drawRect(QRectF(x + 9, y + 27, (w - 18) * (1 - min(1.0, reste / COOLDOWN_S)), 14))

        painter.setPen(QPen(Qt.white))
        painter.drawText(
            QPointF(x + 12, y + 39),
            "Prêt" if reste <= 0 else f"Recharge {reste:.1f} s",
        )

    def draw_stats_hud(self, painter: QPainter) -> None:
        """Panneau en haut a gauche : nom, vie, mana et faim (les autres
        stats s'affichent avec la touche P)."""

        d = self.stats_data

        x, y, w = 10, 10, 230

        if d is None:
            return

        h = 26 + 3 * 22 + 8

        painter.setBrush(QBrush(QColor(0, 0, 0, 190)))
        painter.setPen(QPen(Qt.white, 1))
        painter.drawRect(x, y, w, h)

        painter.setPen(QPen(Qt.white))
        painter.drawText(
            x + 8, y + 18,
            f"{d['nom']} - {d['classe']}  niv {d['niv']}",
        )

        by = y + 26
        self._draw_bar(painter, x + 8, by, w - 16, "HP", d["hp"], d["hp_max"], QColor(200, 40, 40))
        self._draw_bar(painter, x + 8, by + 22, w - 16, "MP", d["mp"], d["mp_max"], QColor(50, 90, 220))
        self._draw_bar(painter, x + 8, by + 44, w - 16, "Faim", d["bouff"], d["bouff_max"], QColor(210, 150, 40))

    def toggle_stats(self) -> None:
        """Affiche ou masque toutes les stats (touche P)."""

        self.stats_open = not self.stats_open

        self.update()

    def draw_stats_panel(self, painter: QPainter) -> None:
        """Panneau des stats complètes, sous le HUD (touche P)."""

        if not self.stats_open:
            return

        lines = self.stats_lines()
        debug = self.debug_lines()
        portes = (self.stats_data or {}).get("equipement") or []

        x, y, w = 10, 120, 340

        # Hauteur : titre, stats, objets portés (une barre chacun), debug.
        h = 30 + 18 * len(lines) + 8
        if portes:
            h += 12 + 22 + 22 * len(portes)
        h += 12 + 18 * len(debug)

        painter.setBrush(QBrush(QColor(0, 0, 0, 215)))
        painter.setPen(QPen(Qt.white, 1))
        painter.drawRect(x, y, w, h)

        painter.setPen(QPen(Qt.white))
        painter.drawText(x + 8, y + 20, "Stats  (P pour fermer)")

        cursor = y + 42

        for line in lines:
            painter.drawText(x + 8, cursor, line)
            cursor += 18

        # Durabilité de chaque objet porté, sous forme de barre.
        if portes:
            cursor += 12
            painter.setPen(QPen(Qt.white))
            painter.drawText(x + 8, cursor, "Équipement porté (durabilité) :")
            cursor += 8

            for objet in portes:
                self._draw_bar(
                    painter,
                    x + 8,
                    cursor,
                    w - 16,
                    f"{objet.get('emplacement_nom', '?')} - {objet.get('nom', '?')}",
                    objet.get("durabilite", 0),
                    objet.get("durabilite_max", 0),
                    self.couleur_durabilite(
                        objet.get("durabilite", 0), objet.get("durabilite_max", 0)
                    ),
                )
                cursor += 22

        cursor += 12
        painter.setPen(QPen(Qt.white))

        for line in debug:
            painter.drawText(x + 8, cursor, line)
            cursor += 18

    @staticmethod
    def couleur_durabilite(durabilite: float, maximum: float) -> QColor:
        """Vert tant que l'objet est en bon état, orange puis rouge quand il
        s'use."""

        ratio = 0.0 if maximum <= 0 else durabilite / maximum

        if ratio > 0.5:
            return QColor(60, 170, 70)

        if ratio > 0.25:
            return QColor(210, 150, 40)

        return QColor(200, 40, 40)

    def handle_treasure_reward(self, payload: bytes) -> None:
        """Affiche le contenu du coffre gagné (envoyé par le serveur)."""

        try:
            data = json.loads(payload.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            return

        level = data.get("niveau", "?")

        if data.get("ok"):

            items = data.get("items") or []

            header = f"Coffre niveau {level}"

            role = data.get("role")

            if role:
                header += f" (rôle {role}{', admin' if data.get('admin') else ''})"

            lines = [header + " :"]
            lines += [f"  {item}" for item in items] or ["  (vide)"]

            self.show_message("\n".join(lines), 8.0)

        else:

            self.show_message(
                f"Coffre niveau {level} : "
                f"{data.get('message', 'erreur')}",
                6.0,
            )

        self.update()

    def draw_treasure_zone(self, painter: QPainter) -> None:
        """Dessine la porte, la clé, le trésor et les messages."""

        has_access = self.can_pass()

        # Porte
        if has_access:
            painter.setBrush(QBrush(Qt.darkGreen))
        else:
            painter.setBrush(QBrush(Qt.darkRed))

        painter.setPen(QPen(Qt.gray, 2))
        painter.drawRect(self.door)

        # Trésor (disparaît quand quelqu'un l'a pris)
        if self.treasure_taker is None:
            painter.setBrush(QBrush(Qt.yellow))
            painter.setPen(QPen(Qt.white, 2))
            painter.drawRect(self.treasure)

            if self.treasure_level:
                painter.drawText(
                    int(self.treasure.x()),
                    int(self.treasure.y()) - 6,
                    f"Trésor niv. {self.treasure_level}",
                )

        # Clé au sol
        if self.key_pos is not None:
            painter.setBrush(QBrush(Qt.cyan))
            painter.setPen(QPen(Qt.white, 2))
            painter.drawEllipse(
                QRectF(
                    self.key_pos[0],
                    self.key_pos[1],
                    self.KEY_SIZE,
                    self.KEY_SIZE,
                )
            )

        painter.setPen(QPen(Qt.white))

        if self.message_frames > 0:
            for index, line in enumerate(self.message.split("\n")):
                painter.drawText(
                    self.WORLD_WIDTH // 2 - 120,
                    40 + 18 * index,
                    line,
                )

    # =============================================================
    # MARCHÉ (touche S)
    # =============================================================

    def open_market(self) -> None:
        """Ouvre la fenêtre du marché (onglets Acheter / Vendre)."""

        if self.market_dialog is not None:
            return

        # Évite deux panneaux superposés
        if self.inventory_open:
            self.toggle_inventory()

        # La fenêtre prend le clavier : les touches de déplacement
        # relâchées pendant ce temps ne doivent pas rester « enfoncées ».
        self.keys.clear()

        dialog = MarketDialog(self.send_market_request, self)

        dialog.finished.connect(self.on_market_closed)

        self.market_dialog = dialog

        dialog.show()
        dialog.demander_donnees_initiales()

    def on_market_closed(self, _result: int = 0) -> None:

        self.market_dialog = None

        self.keys.clear()

        self.setFocus()

    def send_market_request(self, request: dict) -> None:
        """Envoie une requête de marché (JSON) au serveur."""

        self.client.send_packet(
            Packet(
                PacketType.MARKET_REQUEST,
                json.dumps(request).encode("utf-8"),
            )
        )

    def handle_market_response(self, payload: bytes) -> None:
        """Remet la réponse du serveur à la fenêtre du marché."""

        if self.market_dialog is None:
            return

        data = self.decode_json(payload) or {"ok": False, "message": "Réponse illisible"}

        self.refresh_stats_if_changed("market", data)

        self.market_dialog.handle_response(data)

    # =============================================================
    # AMÉLIORATION DES OBJETS (touche U)
    # =============================================================

    def open_upgrade(self) -> None:
        """Ouvre la fenêtre d'amélioration des armes et équipements."""

        if self.upgrade_dialog is not None:
            return

        # Évite deux panneaux superposés
        if self.inventory_open:
            self.toggle_inventory()

        self.keys.clear()

        dialog = UpgradeDialog(self.send_upgrade_request, self)

        dialog.finished.connect(self.on_upgrade_closed)

        self.upgrade_dialog = dialog

        dialog.show()
        dialog.demander_donnees_initiales()

    def on_upgrade_closed(self, _result: int = 0) -> None:

        self.upgrade_dialog = None

        self.keys.clear()

        self.setFocus()

    def send_upgrade_request(self, request: dict) -> None:
        """Envoie une requête d'amélioration (JSON) au serveur."""

        self.client.send_packet(
            Packet(
                PacketType.UPGRADE_REQUEST,
                json.dumps(request).encode("utf-8"),
            )
        )

    def handle_upgrade_response(self, payload: bytes) -> None:
        """Remet la réponse du serveur à la fenêtre d'amélioration."""

        data = self.decode_json(payload) or {"ok": False, "message": "Réponse illisible"}

        self.refresh_stats_if_changed("upgrade", data)

        if self.upgrade_dialog is not None:
            self.upgrade_dialog.handle_response(data)

    # =============================================================
    # ÉQUIPEMENT DES OBJETS (touche E)
    # =============================================================

    def open_equip(self) -> None:
        """Ouvre la fenêtre d'équipement."""

        if self.equip_dialog is not None:
            return

        # Évite deux panneaux superposés
        if self.inventory_open:
            self.toggle_inventory()

        self.keys.clear()

        dialog = EquipDialog(self.send_equip_request, self)

        dialog.finished.connect(self.on_equip_closed)

        self.equip_dialog = dialog

        dialog.show()
        dialog.demander_donnees_initiales()

    def on_equip_closed(self, _result: int = 0) -> None:

        self.equip_dialog = None

        self.keys.clear()

        self.setFocus()

    def send_equip_request(self, request: dict) -> None:
        """Envoie une requête d'équipement (JSON) au serveur."""

        self.client.send_packet(
            Packet(
                PacketType.EQUIP_REQUEST,
                json.dumps(request).encode("utf-8"),
            )
        )

    def handle_equip_response(self, payload: bytes) -> None:
        """Remet la réponse du serveur à la fenêtre d'équipement."""

        data = self.decode_json(payload) or {"ok": False, "message": "Réponse illisible"}

        self.refresh_stats_if_changed("equip", data)

        if self.equip_dialog is not None:
            self.equip_dialog.handle_response(data)

    # =============================================================
    # FUSION D'OBJETS (touche F)
    # =============================================================

    def open_fuse(self) -> None:
        """Ouvre la fenêtre de fusion de deux armes ou équipements."""

        if self.fuse_dialog is not None:
            return

        # Évite deux panneaux superposés
        if self.inventory_open:
            self.toggle_inventory()

        self.keys.clear()

        dialog = FuseDialog(self.send_fuse_request, self)

        dialog.finished.connect(self.on_fuse_closed)

        self.fuse_dialog = dialog

        dialog.show()
        dialog.demander_donnees_initiales()

    def on_fuse_closed(self, _result: int = 0) -> None:

        self.fuse_dialog = None

        self.keys.clear()

        self.setFocus()

    def send_fuse_request(self, request: dict) -> None:
        """Envoie une requête de fusion (JSON) au serveur."""

        self.client.send_packet(
            Packet(
                PacketType.FUSE_REQUEST,
                json.dumps(request).encode("utf-8"),
            )
        )

    def handle_fuse_response(self, payload: bytes) -> None:
        """Remet la réponse du serveur à la fenêtre de fusion."""

        data = self.decode_json(payload) or {"ok": False, "message": "Réponse illisible"}

        self.refresh_stats_if_changed("fuse", data)

        if self.fuse_dialog is not None:
            self.fuse_dialog.handle_response(data)

    # =============================================================
    # ENVOI MOVE
    # =============================================================

    def send_position_to_server(self) -> None:
        """
        Envoie la position actuelle au serveur.
        """

        if not self.client.connected:
            return

        packet = MovePacket(
            int(self.player_x),
            int(self.player_y),
            int(self.player_z),
        )

        try:

            self.client.send_packet(
                packet
            )

        except Exception as exc:

            print(
                "[GAME] Erreur envoi position :",
                repr(exc),
            )

    # =============================================================
    # CLAVIER
    # =============================================================

    def keyPressEvent(
        self,
        event: QKeyEvent,
    ) -> None:
        """
        Enregistre une touche enfoncée.
        """

        # Inventaire ouvert : flèches / PageUp / PageDown font défiler la liste
        if self.inventory_open and event.key() in (
            Qt.Key.Key_Up, Qt.Key.Key_Down, Qt.Key.Key_PageUp, Qt.Key.Key_PageDown,
        ):
            step = {
                Qt.Key.Key_Up: -1,
                Qt.Key.Key_Down: 1,
                Qt.Key.Key_PageUp: -self.INVENTORY_VISIBLE_LINES,
                Qt.Key.Key_PageDown: self.INVENTORY_VISIBLE_LINES,
            }[event.key()]

            self.scroll_inventory(step)

            return

        if event.isAutoRepeat() or self.mort:
            return

        # R : boule de feu vers le curseur
        if event.key() == Qt.Key.Key_R:
            x, y = self.combat.curseur
            self.send_combat_request({"action": "fireball", "x": x, "y": y})
            return

        # O : ouvre le marché
        if event.key() == Qt.Key.Key_O:
            self.open_market()
            return

        # U : ouvre l'amélioration des objets
        if event.key() == Qt.Key.Key_U:
            self.open_upgrade()
            return

        # E : ouvre l'équipement
        if event.key() == Qt.Key.Key_E:
            self.open_equip()
            return

        # F : ouvre la fusion d'objets
        if event.key() == Qt.Key.Key_F:
            self.open_fuse()
            return

        # C : change d'arme parmi celles qui sont équipées
        if event.key() == Qt.Key.Key_C:
            self.combat.choisir_arme_suivante(self.stats_data)
            return

        # I : ouvre / ferme l'inventaire (Échap le ferme aussi)
        if event.key() == Qt.Key.Key_I:
            self.toggle_inventory()
            return

        # P : affiche / masque toutes les stats
        if event.key() == Qt.Key.Key_P:
            self.toggle_stats()
            return

        if event.key() == Qt.Key.Key_Escape and self.inventory_open:
            self.toggle_inventory()
            return

        if event.key() == Qt.Key.Key_Escape and self.stats_open:
            self.toggle_stats()
            return

        self.keys.add(
            event.key()
        )

    def keyReleaseEvent(
        self,
        event: QKeyEvent,
    ) -> None:
        """
        Retire une touche lorsqu'elle est relâchée.
        """

        if event.isAutoRepeat():
            return

        self.keys.discard(
            event.key()
        )

    # =============================================================
    # AFFICHAGE
    # =============================================================

    def paintEvent(self, event) -> None:
        """
        Dessine le monde 2D actuel.

        Ce rendu est volontairement simple :
        la 2D sert de prototype avant la transition vers la 3D.
        """

        painter = QPainter(self)

        painter.setRenderHint(
            QPainter.Antialiasing
        )

        # ---------------------------------------------------------
        # FOND
        # ---------------------------------------------------------

        painter.fillRect(
            self.rect(),
            QBrush(Qt.black),
        )

        # ---------------------------------------------------------
        # MURS
        # ---------------------------------------------------------

        painter.setBrush(
            QBrush(Qt.darkGray)
        )

        painter.setPen(
            QPen(
                Qt.gray,
                2,
            )
        )

        for wall in self.walls:

            painter.drawRect(
                wall
            )

        # ---------------------------------------------------------
        # JOUEURS DISTANTS
        #
        # Les joueurs distants sont dessinés avant le joueur local.
        # Cela permet au joueur local de rester clairement visible.
        # ---------------------------------------------------------

        for player_id, position in list(
            self.remote_players.items()
        ):

            x, y, z = position

            self.draw_remote_player(
                painter,
                player_id,
                x,
                y,
            )

        # ---------------------------------------------------------
        # JOUEUR LOCAL
        # ---------------------------------------------------------

        self.draw_treasure_zone(
            painter
        )

        self.draw_inventory(
            painter
        )

        self.draw_local_player(
            painter
        )

        self.draw_combat(
            painter
        )

        # Seuls la vie, le mana et la faim restent affichés en permanence ;
        # le reste (stats, position...) est dans le panneau de la touche P.
        self.draw_stats_hud(
            painter
        )

        self.draw_stats_panel(
            painter
        )

        self.draw_xp_bar(
            painter
        )

        painter.end()

    # =============================================================
    # INFORMATIONS DEBUG
    # =============================================================

    def draw_debug_info(
        self,
        painter: QPainter,
    ) -> None:
        """
        Affiche les informations utiles pendant le développement.
        """

        painter.setPen(
            QPen(Qt.white)
        )

        painter.drawText(
            10,
            20,
            (
                "Joueurs distants : "
                f"{len(self.remote_players)}"
            ),
        )

        local_id = self.get_local_player_id()

        if local_id is None:

            painter.drawText(
                10,
                40,
                "UUID local : inconnu",
            )

        else:

            painter.drawText(
                10,
                40,
                (
                    "UUID local : "
                    f"{str(local_id)[:8]}"
                ),
            )

        painter.drawText(
            10,
            60,
            (
                "Position : "
                f"{self.player_x}, "
                f"{self.player_y}, "
                f"{self.player_z}"
            ),
        )


    # =============================================================
    # JOUEUR LOCAL
    # =============================================================

    def draw_local_player(
        self,
        painter: QPainter,
    ) -> None:
        """
        Dessine le joueur local.
        """

        painter.setBrush(
            QBrush(Qt.green)
        )

        painter.setPen(
            QPen(
                Qt.white,
                2,
            )
        )

        painter.drawRect(
            QRectF(
                self.player_x,
                self.player_y,
                self.PLAYER_SIZE,
                self.PLAYER_SIZE,
            )
        )

        painter.setPen(
            QPen(Qt.white)
        )

        painter.drawText(
            int(self.player_x),
            int(self.player_y - 5),
            "MOI",
        )

    # =============================================================
    # JOUEUR DISTANT
    # =============================================================

    def draw_remote_player(
        self,
        painter: QPainter,
        player_id: uuid.UUID,
        x: int,
        y: int,
    ) -> None:
        """
        Dessine un joueur distant.
        """

        same_position = (
            abs(x - self.player_x)
            < self.PLAYER_SIZE
            and
            abs(y - self.player_y)
            < self.PLAYER_SIZE
        )

        # ---------------------------------------------------------
        # JOUEUR SUPERPOSÉ AU JOUEUR LOCAL
        # ---------------------------------------------------------

        if same_position:

            painter.setBrush(
                QBrush(Qt.red)
            )

            painter.setPen(
                QPen(
                    Qt.yellow,
                    4,
                )
            )

            painter.drawEllipse(
                QRectF(
                    x - 8,
                    y - 8,
                    self.PLAYER_SIZE + 16,
                    self.PLAYER_SIZE + 16,
                )
            )

        # ---------------------------------------------------------
        # JOUEUR NORMAL
        # ---------------------------------------------------------

        else:

            painter.setBrush(
                QBrush(Qt.red)
            )

            painter.setPen(
                QPen(
                    Qt.white,
                    2,
                )
            )

            painter.drawRect(
                QRectF(
                    x,
                    y,
                    self.PLAYER_SIZE,
                    self.PLAYER_SIZE,
                )
            )

        # ---------------------------------------------------------
        # IDENTIFIANT
        # ---------------------------------------------------------

        painter.setPen(
            QPen(Qt.white)
        )

        painter.drawText(
            int(x),
            int(y - 5),
            str(player_id)[:8],
        )

    # =============================================================
    # FERMETURE
    # =============================================================

    def closeEvent(
        self,
        event,
    ) -> None:
        """
        Ferme proprement le jeu et arrête les threads/timers.
        """

        self.running = False

        if self.market_dialog is not None:
            self.market_dialog.close()

        # ---------------------------------------------------------
        # ARRÊT DES TIMERS
        # ---------------------------------------------------------

        self.game_timer.stop()
        self.network_timer.stop()

        # ---------------------------------------------------------
        # VIDAGE DES TOUCHES
        # ---------------------------------------------------------

        self.keys.clear()

        # ---------------------------------------------------------
        # DÉCONNEXION
        # ---------------------------------------------------------

        

        # ---------------------------------------------------------
        # ATTENTE DU THREAD RÉSEAU
        # ---------------------------------------------------------

        if self.network_thread.is_alive():

            self.network_thread.join(
                timeout=1.0
            )

        event.accept()


def run_game(
    client: Client,
) -> None:
    """
    Lance le prototype 2D.
    """

    app = QApplication.instance()

    owns_app = app is None

    if app is None:

        app = QApplication([])

    window = Game(client)

    window.show()

    window.activateWindow()
    window.raise_()
    window.setFocus()

    if owns_app:

        app.exec()