use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);

    database
        .add_connection(
            "postgres",
            ConnectionConfig::new("postgres://postgres@127.0.0.1/laravel"),
        )
        .apply_env(env);

    if let Some(url) = env.get::<String>("MIGRATOR_DATABASE_URL") {
        if !url.is_empty() {
            database.add_connection(
                "migrator",
                ConnectionConfig::new(url).initialize("SET ROLE taskflow_schema_owner"),
            );
        }
    }

    database
}
