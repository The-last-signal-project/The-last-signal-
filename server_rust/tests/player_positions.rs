use sqlx::SqlitePool;
use the_last_signal_server::database::database_manager::DatabaseManager;
use the_last_signal_server::network::client::Client;
use the_last_signal_server::world::world::{Position, World};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

struct TempDb {
    path: std::path::PathBuf,
    db: DatabaseManager,
}

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(format!("{}-wal", self.path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.path.display()));
    }
}

async fn setup_test_db() -> TempDb {
    let path = std::env::temp_dir().join(format!("tls_pos_test_{}.db", Uuid::new_v4()));
    let url = format!("sqlite:{}", path.display());
    let pool = DatabaseManager::create_database(&url)
        .await
        .expect("create sqlite pool");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("run migrations");
    TempDb {
        path,
        db: DatabaseManager::from_pool(pool),
    }
}

async fn insert_test_account(pool: &SqlitePool, suffix: &str) -> (String, i64) {
    let user_id = format!("user-{suffix}");
    let email = format!("{suffix}@example.com");
    let account_name = format!("char_{suffix}");

    sqlx::query("INSERT INTO users (user_id, email, password_hash) VALUES (?1, ?2, 'hash')")
        .bind(&user_id)
        .bind(&email)
        .execute(pool)
        .await
        .expect("insert user");

    let role_id: i64 = sqlx::query_scalar("SELECT role_id FROM roles WHERE role_name = 'joueur'")
        .fetch_one(pool)
        .await
        .expect("fetch joueur role_id");

    let account_id: i64 = sqlx::query_scalar(
        "INSERT INTO accounts (user_id, account_name, class_name, role_id) VALUES (?1, ?2, 'Guerrier', ?3) RETURNING account_id",
    )
    .bind(&user_id)
    .bind(&account_name)
    .bind(role_id)
    .fetch_one(pool)
    .await
    .expect("insert account");

    (user_id, account_id)
}

async fn connected_tcp_pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client_fut = TcpStream::connect(addr);
    let accept_fut = listener.accept();
    let (c, s) = tokio::join!(client_fut, accept_fut);
    (c.unwrap(), s.unwrap().0)
}

#[tokio::test]
async fn load_player_position_returns_none_when_unset() {
    let temp = setup_test_db().await;
    let (_, account_id) = insert_test_account(temp.db.pool(), "unset").await;

    let loaded = temp.db.load_player_position(account_id).await.unwrap();
    assert_eq!(loaded, None);
}

#[tokio::test]
async fn save_and_load_player_position_updates_single_row() {
    let temp = setup_test_db().await;
    let (_, account_1) = insert_test_account(temp.db.pool(), "upsert1").await;
    let (_, account_2) = insert_test_account(temp.db.pool(), "upsert2").await;

    temp.db
        .save_player_position(account_1, 12, 34, 0)
        .await
        .unwrap();
    temp.db
        .save_player_position(account_2, 200, 100, 3)
        .await
        .unwrap();
    assert_eq!(
        temp.db.load_player_position(account_1).await.unwrap(),
        Some((12, 34, 0))
    );

    temp.db
        .save_player_position(account_1, -5, 99, 2)
        .await
        .unwrap();
    assert_eq!(
        temp.db.load_player_position(account_1).await.unwrap(),
        Some((-5, 99, 2))
    );
    assert_eq!(
        temp.db.load_player_position(account_2).await.unwrap(),
        Some((200, 100, 3))
    );

    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM player_positions WHERE account_id = ?1")
            .bind(account_1)
            .fetch_one(temp.db.pool())
            .await
            .unwrap();
    assert_eq!(count, 1);

    let updated_at: String =
        sqlx::query_scalar("SELECT updated_at FROM player_positions WHERE account_id = ?1")
            .bind(account_1)
            .fetch_one(temp.db.pool())
            .await
            .unwrap();
    assert!(!updated_at.is_empty());
}

#[tokio::test]
async fn deleting_account_cascades_player_position() {
    let temp = setup_test_db().await;
    let (_, account_id) = insert_test_account(temp.db.pool(), "cascade").await;

    temp.db
        .save_player_position(account_id, 7, 8, 9)
        .await
        .unwrap();

    sqlx::query("DELETE FROM accounts WHERE account_id = ?1")
        .bind(account_id)
        .execute(temp.db.pool())
        .await
        .unwrap();

    assert_eq!(
        temp.db.load_player_position(account_id).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn disconnect_before_spawn_preserves_existing_saved_position() {
    let temp = setup_test_db().await;
    let (user_id, account_id) = insert_test_account(temp.db.pool(), "nospawn").await;
    let world = World::new();

    temp.db
        .save_player_position(account_id, 150, 80, 0)
        .await
        .unwrap();

    let (_peer, stream) = connected_tcp_pair().await;
    let mut client = Client::new(stream, temp.db.pool().clone(), world.clone());
    client.set_user_id(Some(user_id));
    client.set_account_id(Some(account_id));

    client.disconnect().await;

    assert!(world.get_position(client.session_id()).await.is_none());
    assert_eq!(
        temp.db.load_player_position(account_id).await.unwrap(),
        Some((150, 80, 0))
    );
}

#[tokio::test]
async fn client_saves_position_on_disconnect_and_restores_on_reconnect() {
    let temp = setup_test_db().await;
    let (user_id, account_id) = insert_test_account(temp.db.pool(), "reconnect").await;
    let world = World::new();

    // Session 1: spawn without prior saved position -> move -> disconnect.
    let (_peer1, stream1) = connected_tcp_pair().await;
    let mut client1 = Client::new(stream1, temp.db.pool().clone(), world.clone());
    client1.set_user_id(Some(user_id.clone()));
    client1.set_account_id(Some(account_id));

    assert!(client1.spawn().await);
    let initial = world.get_position(client1.session_id()).await.unwrap();
    assert!((0..100).contains(&initial.x) && (0..100).contains(&initial.y));

    let moved = Position::new(42, 77, 1);
    world.set_position(client1.session_id(), moved).await;
    client1.disconnect().await;

    assert!(world.get_position(client1.session_id()).await.is_none());
    assert_eq!(
        temp.db.load_player_position(account_id).await.unwrap(),
        Some((42, 77, 1))
    );

    // Session 2: reconnect with the same account -> restores (42, 77, 1), move again -> disconnect.
    let (_peer2, stream2) = connected_tcp_pair().await;
    let mut client2 = Client::new(stream2, temp.db.pool().clone(), world.clone());
    client2.set_user_id(Some(user_id));
    client2.set_account_id(Some(account_id));

    assert!(client2.spawn().await);
    let restored = world.get_position(client2.session_id()).await.unwrap();
    assert_eq!((restored.x, restored.y, restored.z), (42, 77, 1));

    let moved_again = Position::new(88, 120, 0);
    world.set_position(client2.session_id(), moved_again).await;
    client2.disconnect().await;

    assert_eq!(
        temp.db.load_player_position(account_id).await.unwrap(),
        Some((88, 120, 0))
    );
}
