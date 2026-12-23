#![cfg(feature = "db-verify")]

use laravel::db::DatabaseManager;
use laravel::testing::prelude::*;

#[laravel::test]
async fn verify_runtime_connection(app: Application) {
    let manager = app.resolve::<DatabaseManager>().await;
    let conn = manager.default_connection().expect("default connection not found");

    let rows = conn
        .query("SELECT current_user, session_user, current_database()")
        .select()
        .await
        .expect("runtime query failed");

    let row = rows.first().expect("no rows returned");
    let current_user: String = row.try_get("current_user").expect("current_user");
    let session_user: String = row.try_get("session_user").expect("session_user");
    let current_database: String = row.try_get("current_database").expect("current_database");

    assert_eq!(
        current_user, "taskflow_app",
        "expected taskflow_app, got {}",
        current_user
    );
    assert_eq!(
        session_user, "taskflow_app",
        "expected taskflow_app, got {}",
        session_user
    );
    assert_eq!(
        current_database, "taskflow_dev",
        "expected taskflow_dev, got {}",
        current_database
    );
}

#[laravel::test]
async fn verify_migrator_connection(app: Application) {
    let manager = app.resolve::<DatabaseManager>().await;
    let conn = manager
        .connection("migrator")
        .expect("migrator connection not registered");

    let rows = conn
        .query(
            "
            SELECT
                current_user,
                session_user,
                current_database(),
                has_schema_privilege(current_user, 'public', 'CREATE') AS public_create,
                has_schema_privilege(current_user, 'private', 'CREATE') AS private_create
        ",
        )
        .select()
        .await
        .expect("migrator query failed");

    let row = rows.first().expect("no rows returned");
    let current_user: String = row.try_get("current_user").expect("current_user");
    let session_user: String = row.try_get("session_user").expect("session_user");
    let current_database: String = row.try_get("current_database").expect("current_database");
    let public_create: bool = row.try_get("public_create").expect("public_create");
    let private_create: bool = row.try_get("private_create").expect("private_create");

    assert_eq!(
        current_user, "taskflow_schema_owner",
        "expected taskflow_schema_owner, got {}",
        current_user
    );
    assert_eq!(
        session_user, "taskflow_migrator",
        "expected taskflow_migrator, got {}",
        session_user
    );
    assert_eq!(
        current_database, "taskflow_dev",
        "expected taskflow_dev, got {}",
        current_database
    );
    assert!(public_create, "expected public CREATE privilege");
    assert!(private_create, "expected private CREATE privilege");
}
