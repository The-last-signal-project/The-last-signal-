use tokio::{
    io::AsyncWriteExt,
    net::TcpStream,
    time::{interval, Duration},
    sync::broadcast,
};

use sqlx::SqlitePool;
use uuid::Uuid;
use crate::auth::user_manager::UserManager;
use crate::auth::session_manager::SessionManager;
use crate::database::database_manager::DatabaseManager;
use log::{
    debug,
    error,
    info,
    warn
};
use rand::RngExt;
use crate::network::handler::{PacketHandler,HandlerResult};
use crate::world::world::{World,Position};
use crate::network::packet::{
    receive_packet,
    send_packet,
    BanInfo,
    BanType,
    Packet,
    PacketType,
};


pub struct Client {

    stream: TcpStream,

    pool: SqlitePool,

    session_id: Uuid,

    client_id: Option<i64>,

    user_id: Option<String>,

    account_id: Option<i64>,
    world: World,

    /// Vrai une fois que le joueur est entré dans le monde (paquet SPAWN).
    spawned: bool,
}


impl Client {

    // ============================================================
    // CONSTRUCTEUR
    // ============================================================

    pub fn new(
        stream: TcpStream,
        pool: SqlitePool,
        world: World,
    ) -> Self {

        Self {
            stream,

            pool,

            session_id: Uuid::new_v4(),

            client_id: None,

            user_id: None,

            account_id: None,
            world,
            spawned: false,
        }
    }


    // ============================================================
    // BOUCLE PRINCIPALE
    // ============================================================

    pub async fn run(&mut self) {

        let peer = self
            .stream
            .peer_addr()
            .map(|addr| addr.to_string())
            .unwrap_or_else(|_| "adresse inconnue".to_string());


        info!(
            "Client connecté : {} ",
            peer,
            
        );
        let mut world_rx =
         self.world.subscribe();
         let session_packet = Packet::new(
    PacketType::Session,
    self.session_id.as_bytes().to_vec(),
);

if let Err(e) = send_packet(
    &mut self.stream,
    &session_packet,
).await {
    error!(
        "Impossible d'envoyer le paquet SESSION  : {}",
        
        e
    );

    self.disconnect().await;
    return;
}

info!(
    "Paquet SESSION envoyé"
);
let snapshot = self.world.snapshot().await;
info!(
    " Synchronisation initiale : {} joueur(s)",
    
    snapshot.len()
);
for (player_id, position) in snapshot {
    let packet = World::player_state_packet(
        player_id,
        position,
    );

    if let Err(e) = send_packet(
    &mut self.stream,
    &packet,
).await {
    error!(
        "[{}] Erreur lors de l'envoi du snapshot : {}",
        player_id,
        e
    );

    self.disconnect().await;
    return;
}
}

// État courant de la clé et du trésor (le joueur le reçoit même avant de spawner).
let zone_packet = self.world.zone_state_packet().await;
if let Err(e) = send_packet(
    &mut self.stream,
    &zone_packet,
).await {
    error!(
        "Impossible d'envoyer l'état de la zone : {}",
        e
    );
    self.disconnect().await;
    return;
}
// Le joueur n'apparaît dans le monde (et n'est diffusé aux autres)
// qu'au paquet SPAWN, envoyé par le jeu une fois connecté et son compte choisi.


         





    


        // --------------------------------------------------------
        // Timer de vérification du ban
        // --------------------------------------------------------

        let mut ban_checker =
            interval(Duration::from_secs(1));


        // interval() déclenche immédiatement son premier tick.
        //
        // On le consomme donc ici pour que la première véritable
        // vérification ait lieu après 1 seconde.
        ban_checker.tick().await;


        // ========================================================
        // BOUCLE
        // ========================================================

        loop {

            tokio::select! {

                // =================================================
                // RÉCEPTION DES PAQUETS
                // =================================================

                packet = receive_packet(
                    &mut self.stream
                ) => {

                    match packet {

                        Ok(packet) => {

                            debug!(
                                "[{}] Paquet reçu : {:?}",
                                self.session_id,
                                packet.packet_type
                            );


                            debug!(
                                "[{}] Payload : {}",
                                self.session_id,
                                String::from_utf8_lossy(
                                    &packet.payload
                                )
                            );


                            // -----------------------------------------
                            // Traitement du paquet
                            // -----------------------------------------
                            match PacketHandler::handle(
    self,
    packet,
    self.pool.clone(),
    self.world.clone(),
).await {

    HandlerResult::Response(response) => {

        if let Err(e) =
            send_packet(
                &mut self.stream,
                &response
            ).await
        {
            error!(
                "Erreur d'envoi  : {}",
                
                e
            );

            break;
        }
    }

    HandlerResult::Disconnect => {


        break;
    }

    HandlerResult::Nothing => {
        // Aucun paquet de réponse.
    }
}
                            
                        }


                        // ---------------------------------------------
                        // Erreur / déconnexion du client
                        // ---------------------------------------------

                        Err(e) => {
                            
                            debug!(
                                "Déconnexion du client [{}] : {}",
                                self.session_id,
                                e
                            );

                            break;
                        }
                    }
                }


                // =================================================
                // VÉRIFICATION DU BAN
                // =================================================

                _ = ban_checker.tick() => {

                    // ---------------------------------------------
                    // Aucun utilisateur authentifié
                    // ---------------------------------------------
                    //
                    // Il n'y a aucun intérêt à vérifier les bans
                    // si le client n'est pas encore connecté.
                    //
                    // ---------------------------------------------

                    if self.user_id.is_none() {
                        continue;
                    }


                    // ---------------------------------------------
                    // Recherche d'un ban actif
                    // ---------------------------------------------

                    match self.get_ban_info().await {

                        Ok(Some(ban)) => {

                            info!(
                                "Ban détecté [{}] | Type : {:?} | Raison : {}",
                                self.session_id,
                                ban.ban_type,
                                ban.reason
                            );


                            // -----------------------------------------
                            // Création du paquet BAN
                            // -----------------------------------------

                            let payload =
                                Self::encode_ban_payload(
                                    &ban
                                );


                            let packet =
                                Packet::new(
                                    PacketType::BAN,
                                    payload
                                );


                            // -----------------------------------------
                            // Envoi du BAN
                            // -----------------------------------------

                            match send_packet(
                                &mut self.stream,
                                &packet
                            ).await {

                                Ok(()) => {

                                    info!(
                                        "Paquet BAN envoyé [{}]",
                                        self.session_id
                                    );
                                }


                                Err(e) => {

                                    error!(
                                        "Impossible d'envoyer le BAN [{}] : {}",
                                        self.session_id,
                                        e
                                    );
                                }
                            }


                            // -----------------------------------------
                            // Déconnexion
                            // -----------------------------------------
                            
                            break;
                        }


                        // ---------------------------------------------
                        // Aucun ban
                        // ---------------------------------------------

                        Ok(None) => {

                            // Rien à faire.
                        }


                        // ---------------------------------------------
                        // Erreur SQL
                        // ---------------------------------------------

                        Err(e) => {

                            error!(
                                "Erreur lors de la vérification du ban : {}",
                                
                                e
                            );

                            break;
                        }
                    }
                }
                packet = world_rx.recv() => {

    match packet {

        Ok(packet) => {

            if let Err(e) =
                send_packet(
                    &mut self.stream,
                    &packet
                ).await
            {

                error!(
                    "Erreur d'envoi du paquet monde : {}",
                    
                    e
                );

                break;
            }
        }

        Err(
            broadcast::error::RecvError::Lagged(
                count
            )
        ) => {

            debug!(
                "Client en retard de {} paquets monde",
                
                count
            );
        }

        Err(
            broadcast::error::RecvError::Closed
        ) => {

            error!(
                "Canal monde fermé"
            );

            break;
        }
    }
}
            }
        }


        // ========================================================
        // FIN DE SESSION
        // ========================================================


self.disconnect().await;

info!(
    "Fin de session ",
    
);
}

        
    


    // ============================================================
    // RÉCUPÉRATION DES INFORMATIONS DE BAN
    // ============================================================

    pub async fn get_ban_info(
        &self,
    ) -> Result<Option<BanInfo>, sqlx::Error> {

        let user_id =
            match self.user_id() {

                Some(id) => id,

                None => {
                    return Ok(None);
                }
            };


        // ========================================================
        // BAN PERMANENT
        // ========================================================

        if let Some((reason,)) =
            sqlx::query_as::<_, (Option<String>,)>(
                r#"
                SELECT raison
                FROM bansperm
                WHERE user_id = ?
                LIMIT 1
                "#
            )
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?
        {

            return Ok(Some(
                BanInfo {

                    ban_type:
                        BanType::Permanent,

                    reason:
                        reason.unwrap_or_else(
                            || "Aucune raison fournie".to_string()
                        ),

                    date_deban:
                        None,
                }
            ));
        }


        // ========================================================
        // BAN TEMPORAIRE
        // ========================================================

        if let Some((reason, date_deban)) =
            sqlx::query_as::<_, (Option<String>, String)>(
                r#"
                SELECT
                    raison,
                    date_deban

                FROM bansferme

                WHERE user_id = ?

                  AND datetime(date_deban)
                      > CURRENT_TIMESTAMP

                LIMIT 1
                "#
            )
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?
        {

            return Ok(Some(
                BanInfo {

                    ban_type:
                        BanType::Temporary,

                    reason:
                        reason.unwrap_or_else(
                            || "Aucune raison fournie".to_string()
                        ),

                    date_deban:
                        Some(date_deban),
                }
            ));
        }


        // ========================================================
        // PAS DE BAN
        // ========================================================

        Ok(None)
    }


    // ============================================================
    // ENCODAGE DU PAQUET BAN
    // ============================================================

    fn encode_ban_payload(
        ban: &BanInfo,
    ) -> Vec<u8> {

        format!(
            "{}\0{}\0{}",
            ban.ban_type as u8,

            ban.reason,

            ban.date_deban
                .as_deref()
                .unwrap_or("")
        )
        .into_bytes()
    }


    // ============================================================
    // MARQUER COMME DÉCONNECTÉ
    // ============================================================

   // ============================================================
// MARQUER COMME DÉCONNECTÉ
// ============================================================

async fn mark_disconnected(&self) {
    let user_id = match self.user_id() {
        Some(id) => id.to_string(),
        None => return,
    };

    let manager = UserManager::new(self.pool.clone());

    match manager.set_status(&user_id, "DISCONNECTED").await {
        Ok(true) => {
            debug!(
                "Utilisateur  marqué comme DISCONNECTED ",
                
            );
        }

        Ok(false) => {
            warn!(
                "Utilisateur introuvable lors de la déconnexion : ",
               
            );
        }

        Err(e) => {
            error!(
                "Impossible de mettre le joueur en DISCONNECTED  : {}",
               
                e
            );
        }
    }
}


    // ============================================================
    // SET USER ID
    // ============================================================

    pub fn set_user_id(
        &mut self,
        id: Option<String>,
    ) {

        self.user_id = id;
    }


    // ============================================================
    // GET USER ID
    // ============================================================

    pub fn user_id(
        &self,
    ) -> Option<&str> {

        self.user_id
            .as_deref()
    }


    // ============================================================
    // SET CLIENT ID
    // ============================================================

    pub fn set_client_id(
        &mut self,
        id: Option<i64>,
    ) {

        self.client_id = id;
    }


    // ============================================================
    // GET CLIENT ID
    // ============================================================

    pub fn client_id(
        &self,
    ) -> Option<i64> {

        self.client_id
    }
    pub fn session_id(
    &self,
) -> Uuid {

    self.session_id
}


    // ============================================================
    // SET ACCOUNT ID
    // ============================================================

    pub fn set_account_id(
        &mut self,
        id: Option<i64>,
    ) {

        self.account_id = id;
    }


    // ============================================================
    // GET ACCOUNT ID
    // ============================================================

    pub fn account_id(
        &self,
    ) -> Option<i64> {

        self.account_id
    }


    // ============================================================
    // SPAWN
    // ============================================================

    /// Le monde partagé (positions, zone, combat).
    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn is_spawned(&self) -> bool {
        self.spawned
    }

    async fn load_spawn_position(&self) -> Position {
        if let Some(account_id) = self.account_id() {
            match DatabaseManager::from_pool(self.pool.clone())
                .load_player_position(account_id)
                .await
            {
                Ok(Some((x, y, z))) => return Position::new(x, y, z),
                Ok(None) => {}
                Err(e) => {
                    error!(
                        "Impossible de charger la position du compte [{}] : {}",
                        account_id, e
                    );
                }
            }
        }

        let mut rng = rand::rng();
        Position::new(rng.random_range(0..100), rng.random_range(0..100), 0)
    }

    async fn save_current_position(&self) {
        let Some(account_id) = self
            .world
            .compte_de(self.session_id)
            .await
            .or_else(|| self.account_id())
        else {
            return;
        };

        let Some(position) = self.world.get_position(self.session_id).await else {
            return;
        };

        if let Err(e) = DatabaseManager::from_pool(self.pool.clone())
            .save_player_position(account_id, position.x, position.y, position.z)
            .await
        {
            error!(
                "Impossible de sauvegarder la position du compte [{}] : {}",
                account_id, e
            );
        }
    }

    /// Fait entrer le joueur dans le monde : restaure sa dernière position
    /// sauvegardée (ou choisit une position de départ aléatoire), puis diffuse
    /// son état à tous (lui compris). Sans effet s'il a déjà spawné.
    pub async fn spawn(&mut self) -> bool {
        if self.spawned {
            return false;
        }

        let spawn_position = self.load_spawn_position().await;

        self.world
            .set_position(self.session_id, spawn_position)
            .await;

        // Le combat retrouve le compte du joueur à partir de sa session.
        if let Some(account_id) = self.account_id() {
            self.world
                .enregistrer_compte(self.session_id, account_id)
                .await;
        }

        self.world
            .broadcast_player_state(self.session_id, spawn_position);

        self.spawned = true;
        true
    }


      // ============================================================
    // NETTOYAGE DE LA SESSION
    // ============================================================

    async fn cleanup_session(&mut self) {
        if self.spawned {
            self.save_current_position().await;
            self.world.remove_player(self.session_id).await;
            self.world.broadcast_player_remove(self.session_id);
            self.spawned = false;
        }

        self.mark_disconnected().await;

        if let Err(e) = SessionManager::new(self.pool.clone())
            .close(&self.session_id.to_string(), "Fin de session")
            .await
        {
            error!(
                "Impossible de terminer la session [{}] : {}",
                self.session_id,
                e
            );
        }

        if let Err(e) = self.stream.shutdown().await {
            error!(
                "Erreur lors de la fermeture du socket [{}] : {}",
                self.session_id,
                e
            );
        } else {
            info!("Client déconnecté [{}]", self.session_id);
        }
    }

    // ============================================================
    // DÉCONNEXION
    // ============================================================

    pub async fn disconnect(&mut self) {
        self.cleanup_session().await;
    }
}

